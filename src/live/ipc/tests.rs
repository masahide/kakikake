use super::*;
use std::{
    io::ErrorKind,
    time::{Duration, Instant},
};

pub(super) fn name() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).unwrap();
    format!("{:032x}", u128::from_le_bytes(bytes))
}

fn error<T>(value: io::Result<T>) -> ErrorKind {
    value.err().expect("拒否する操作").kind()
}

#[test]
fn names_and_request_lengths_are_checked_before_connecting() {
    for bad in [
        "",
        "a",
        &"1".repeat(31),
        &"f".repeat(33),
        &"A".repeat(32),
        &"x".repeat(32),
        &format!("{}\\", "0".repeat(31)),
    ] {
        assert_eq!(error(listen(bad, |b| b)), ErrorKind::InvalidInput);
        assert_eq!(error(call(bad, b"")), ErrorKind::InvalidInput);
    }
    assert_eq!(
        error(call(&name(), &vec![0; 20 * 1024 * 1024 + 1])),
        ErrorKind::InvalidInput
    );
}

#[test]
fn binary_frames_and_repeated_connections_are_intact() {
    let id = name();
    let _server = listen(&id, |mut b| {
        b.reverse();
        b
    })
    .unwrap();
    for input in [
        vec![0, 255, 10, 0],
        vec![],
        (0..500_000).map(|x| x as u8).collect(),
    ] {
        let output = call(&id, &input).unwrap();
        assert!(output.iter().eq(input.iter().rev()));
    }
}

#[test]
fn duplicate_listener_is_rejected_and_an_idle_server_stops() {
    let id = name();
    let server = listen(&id, |b| b).unwrap();
    assert!(listen(&id, |_| vec![]).is_err());
    assert_eq!(call(&id, b"ping").unwrap().len(), 4);
    let start = Instant::now();
    drop(server);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(call(&id, b"").is_err());
    let _again = listen(&id, |b| b).unwrap();
}

#[cfg(windows)]
fn raw(name: &str) -> std::fs::File {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\pipe\kakikake-{name}"))
        .unwrap()
}

#[cfg(unix)]
fn raw(name: &str) -> UnixStream {
    Name::new(name)
        .unwrap()
        .connect(Instant::now() + IO_LIMIT)
        .unwrap()
}

#[test]
fn truncated_or_oversize_requests_are_never_dispatched_and_do_not_block_the_next_client() {
    use std::io::Write;
    for fragment in [
        vec![9, 0],
        vec![4, 0, 0, 0, 1],
        u32::MAX.to_le_bytes().to_vec(),
    ] {
        let id = name();
        let (tx, rx) = std::sync::mpsc::channel();
        let server = start(
            &id,
            move |b| {
                tx.send(b.len()).unwrap();
                b
            },
            Duration::from_millis(200),
        )
        .unwrap();
        let mut peer = raw(&id);
        peer.write_all(&fragment).unwrap();
        let answer = call(&id, &[1, 2, 3]).unwrap();
        assert_eq!(answer.len(), 3);
        drop(peer);
        drop(server);
        assert_eq!(rx.iter().collect::<Vec<_>>(), [3]);
    }
}

#[test]
fn shutdown_cancels_accept_and_incomplete_frames_but_finishes_an_accepted_reply() {
    use std::io::Write;
    let id = name();
    let server = listen(&id, |b| b).unwrap();
    let mut peer = raw(&id);
    peer.write_all(&[1, 0, 0, 0]).unwrap();
    let start = Instant::now();
    drop(server);
    assert!(start.elapsed() < Duration::from_secs(2));
    drop(peer);

    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    let server = listen(&id, move |b| {
        tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(60));
        b
    })
    .unwrap();
    let client = thread::spawn(move || call(&id, &[0; 100_000]));
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
    drop(server);
    assert_eq!(client.join().unwrap().unwrap().len(), 100_000);
}

#[test]
fn client_timeout_does_not_resend_after_delivery() {
    let id = name();
    let (tx, rx) = std::sync::mpsc::channel();
    let server = listen(&id, move |b| {
        tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(240));
        b
    })
    .unwrap();
    #[cfg(windows)]
    let me = &User::current().unwrap();
    #[cfg(unix)]
    let me = geteuid().as_raw();
    let result = exchange(
        &Name::new(&id).unwrap(),
        me,
        &[0; 4],
        IO_LIMIT,
        Duration::from_millis(90),
    );
    assert_eq!(error(result), ErrorKind::TimedOut);
    drop(server);
    assert_eq!(rx.iter().count(), 1);
}

#[test]
fn a_nonreading_peer_cannot_block_either_writer() {
    use std::io::Write;
    let id = Name::new(&name()).unwrap();
    #[cfg(windows)]
    let me = &User::current().unwrap();
    #[cfg(windows)]
    let _silent = me.create(&id).unwrap();
    #[cfg(unix)]
    let me = geteuid().as_raw();
    #[cfg(unix)]
    let _silent = id.bind().unwrap();
    let result = exchange(
        &id,
        me,
        &vec![42; 500_000],
        Duration::from_millis(200),
        IO_LIMIT,
    );
    assert_eq!(error(result), ErrorKind::TimedOut);

    let id = name();
    let server = start(
        &id,
        |b| if b.is_empty() { vec![0; 500_000] } else { b },
        Duration::from_millis(200),
    )
    .unwrap();
    let mut peer = raw(&id);
    peer.write_all(&0u32.to_le_bytes()).unwrap();
    assert_eq!(call(&id, &[0; 3]).unwrap().len(), 3);
    drop(peer);
    drop(server);
}

#[test]
fn only_one_client_enters_the_handler_at_a_time() {
    let id = name();
    let _server = listen(&id, |b| b).unwrap();
    thread::scope(|s| {
        for i in 0..6 {
            let id = &id;
            s.spawn(move || {
                for _ in 0..4 {
                    let req = vec![i; 100_000];
                    assert!(call(id, &req).unwrap() == req);
                }
            });
        }
    });
}

#[cfg(windows)]
#[test]
fn oversize_reply_header_is_rejected_before_allocation() {
    use std::io::Write;
    let id = name();
    let mut pipe = Pipe::new(
        User::current()
            .unwrap()
            .create(&Name::new(&id).unwrap())
            .unwrap(),
    )
    .unwrap();
    let mut sender = raw(&id);
    pipe.accept(&event().unwrap()).unwrap();
    sender
        .write_all(&((RESPONSE + 1) as u32).to_le_bytes())
        .unwrap();
    assert_eq!(
        error(pipe.receive(RESPONSE, Wait::until(Instant::now() + IO_LIMIT))),
        ErrorKind::InvalidData
    );
}

#[cfg(unix)]
#[test]
fn oversize_reply_header_is_rejected_before_allocation() {
    let (mut sender, socket) = UnixStream::pair().unwrap();
    sender
        .write_all(&((RESPONSE + 1) as u32).to_le_bytes())
        .unwrap();
    let mut frame = Frame {
        socket: &socket,
        until: Instant::now() + IO_LIMIT,
        stop: None,
    };
    assert_eq!(error(frame.receive(RESPONSE)), ErrorKind::InvalidData);
}

#[cfg(unix)]
#[test]
fn a_mismatched_expected_owner_never_dispatches_a_request() {
    let id = name();
    let (tx, rx) = std::sync::mpsc::channel();
    let server = listen(&id, move |b| {
        tx.send(()).unwrap();
        b
    })
    .unwrap();
    let other = geteuid().as_raw() ^ 1;
    let result = exchange(&Name::new(&id).unwrap(), other, &[1], IO_LIMIT, IO_LIMIT);
    assert_eq!(error(result), ErrorKind::PermissionDenied);
    assert_eq!(call(&id, b"ok").unwrap(), b"ok");
    drop(server);
    assert_eq!(rx.iter().count(), 1);
}

#[test]
fn an_early_disconnect_does_not_end_the_listener() {
    let id = name();
    let _server = listen(&id, |b| b).unwrap();
    #[cfg(windows)]
    let name = Name::new(&id).unwrap();
    for _ in 0..16 {
        #[cfg(windows)]
        drop(connect(&name, Wait::until(Instant::now() + IO_LIMIT)).unwrap());
        #[cfg(unix)]
        drop(raw(&id));
    }
    assert_eq!(call(&id, &[0; 3]).unwrap().len(), 3);
}
