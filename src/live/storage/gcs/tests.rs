use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Instant;

const REMOTE: &str = "gs://test-bucket/work/本";
const SLOT: &str = "ab/abcdef0123456789abcdef0123456789";
const ROOT: &str = "/storage/v1/b/test-bucket/o";
const PREFIX: &str = "work%2F%E6%9C%AC%2F";
const OBJECT: &str = "ab%2Fabcdef0123456789abcdef0123456789";

#[test]
fn only_bucket_and_dedicated_prefix_with_explicit_loopback_override() {
    assert_eq!(validate(REMOTE, None), Ok(()));
    assert_eq!(
        validate(
            "gs://test.example.com/path_1/~file-2",
            Some("127.0.0.1:65535")
        ),
        Ok(())
    );
    for remote in [
        "gs://bucket",
        "gs://bucket/",
        "gs://bucket//a",
        "gs://bucket/a/",
        "gs://bucket/a//b",
        "gs://bucket/.",
        "gs://bucket/../a",
        "gs://bucket/a/..",
        "gs://bucket/a%2Fb",
        "gs://bucket/a\\b",
        "gs://bucket/a#b",
        "gs://bucket/a?b",
        "gs://bucket/a\r\nX",
        "gs://bucket@else/a",
        "gs://bucket:80/a",
        "gs://127.0.0.1/a",
        "gs://BAD/a",
        "gs://x/a",
        "https://example.invalid/v",
        &format!("gs://bucket/{}", "a".repeat(989)),
    ] {
        assert_eq!(validate(remote, None), Err(Fault::Invalid));
    }
    for emulator in [
        "",
        "localhost:80",
        "127.0.0.1:0",
        "127.0.0.1:65536",
        "127.0.0.2:8080",
        "127.0.0.1:80@other",
        "127.0.0.1:80/x",
        "http://127.0.0.1:80",
        "[::1]:80",
        "0.0.0.0:80",
    ] {
        assert_eq!(validate(REMOTE, Some(emulator)), Err(Fault::Invalid));
    }
}

#[test]
fn invalid_preconditions_cannot_become_unconditional_requests() {
    for value in [
        "",
        "0",
        "01",
        "+5",
        "-1",
        "1&arg=2",
        "2\n",
        "9223372036854775808",
    ] {
        assert_eq!(generation(value), Err(Fault::Invalid));
    }
    for name in [
        "",
        "HEAD",
        "../head",
        "a/b",
        &SLOT.to_uppercase(),
        &SLOT[1..],
        &SLOT[..34],
        &format!("{SLOT}/x"),
    ] {
        assert_eq!(limit(name), Err(Fault::Invalid));
    }
    replay(vec![], |g| {
        assert_eq!(g.delete(HEAD, "1"), Err(Fault::Invalid));
        assert_eq!(g.delete(SLOT, "0"), Err(Fault::Invalid));
        assert_eq!(g.put(HEAD, Some("0"), b"h"), Err(Fault::Invalid));
        assert_eq!(g.put(HEAD, None, b""), Err(Fault::Invalid));
        assert_eq!(g.put(SLOT, Some("7"), b""), Err(Fault::Invalid));
        assert_eq!(g.put(SLOT, None, b"late"), Err(Fault::Invalid));
        assert_eq!(
            g.put(SLOT, Some("7"), &vec![0; BODY_LIMIT + 1]),
            Err(Fault::Invalid)
        );
    });
}

fn reply(status: u16, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Response\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

// Loopback only. Capture requests to check the exact conditions on the wire,
// independently of what a given version of fake-gcs-server enforces.
fn replay(replies: Vec<String>, test: impl FnOnce(&mut Gcs)) -> Vec<(String, Vec<u8>)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = listener.local_addr().unwrap().to_string();
    let server = thread::spawn(move || {
        let mut requests = Vec::new();
        for reply in replies {
            let start = Instant::now();
            let stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(start.elapsed() < Duration::from_secs(5));
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(stream);
            let mut headers = reader.by_ref().lines().map(Result::unwrap);
            let line = headers.next().unwrap();
            let mut length = 0;
            for header in headers.take_while(|h| !h.is_empty()) {
                let (key, value) = header.split_once(':').unwrap();
                assert!(!key.eq_ignore_ascii_case("Authorization"));
                if key.eq_ignore_ascii_case("Content-Length") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            requests.push((line.strip_suffix(" HTTP/1.1").unwrap().to_owned(), body));
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
        requests
    });
    let mut client = Gcs::open(REMOTE, Some(&endpoint)).unwrap();
    assert!(client.auth.is_none());
    test(&mut client);
    server.join().unwrap()
}

#[test]
fn head_404_requires_an_empty_version_listing_for_just_this_prefix() {
    let missing = reply(404, "", "");
    let requests = replay(
        vec![
            missing.clone(),
            reply(200, "", r#"{"kind":"storage#objects"}"#),
            missing.clone(),
            missing.clone(),
            missing.clone(),
            reply(403, "", ""),
            missing.clone(),
            reply(200, "", "{}"),
            missing.clone(),
            reply(
                200,
                "",
                r#"{"kind":"storage#objects","items":[{"name":"work/本/old"}]}"#,
            ),
            missing.clone(),
            reply(
                200,
                "",
                r#"{"kind":"storage#objects","nextPageToken":"next"}"#,
            ),
            missing,
            reply(
                200,
                "",
                r#"{"kind":"storage#objects","items":[{"name":"work/本/head"}]}"#,
            ),
        ],
        |g| {
            assert!(g.head().unwrap().is_none());
            for expected in [
                Fault::Invalid,
                Fault::Auth,
                Fault::Corrupt,
                Fault::Corrupt,
                Fault::Corrupt,
                Fault::Stale,
            ] {
                assert_eq!(g.head().unwrap_err(), expected);
            }
        },
    );
    assert_eq!(requests[0].0, format!("GET {ROOT}/{PREFIX}head?alt=media"));
    assert!(requests[1].0.starts_with(&format!(
        "GET {ROOT}?prefix={PREFIX}&maxResults=1&versions=true&"
    )));
}

#[test]
fn only_the_listed_generation_is_read_or_deleted() {
    let requests = replay(
        vec![
            reply(200, "x-goog-generation: 7\r\n", ""),
            reply(200, "x-goog-generation: 8\r\n", "data"),
            reply(200, "x-goog-generation: 9\r\n", "other"),
            reply(412, "", ""),
            reply(204, "", ""),
            reply(404, "", ""),
            reply(200, "", r#"{"kind":"storage#objects"}"#),
            reply(404, "", ""),
            reply(404, "", ""),
        ],
        |g| {
            let reserved = g.latest(SLOT).unwrap().unwrap();
            assert_eq!(reserved.revision, "7");
            assert!(reserved.data.is_empty());
            assert_eq!(g.read(SLOT, "8").unwrap(), b"data");
            assert_eq!(g.read(SLOT, "8"), Err(Fault::Stale));
            assert_eq!(g.delete(SLOT, "7"), Err(Fault::Stale));
            g.delete(SLOT, "8").unwrap();
            assert_eq!(g.delete(SLOT, "8"), Err(Fault::Missing));
            assert_eq!(g.delete(SLOT, "8"), Err(Fault::Invalid));
        },
    );
    assert_eq!(
        requests[1].0,
        format!("GET {ROOT}/{PREFIX}{OBJECT}?alt=media&generation=8&ifGenerationMatch=8")
    );
    assert_eq!(
        requests[4].0,
        format!("DELETE {ROOT}/{PREFIX}{OBJECT}?generation=8&ifGenerationMatch=8")
    );
}

#[test]
fn writes_require_the_right_generation_and_matching_receipt() {
    let receipt = |name: &str, g: u64, size: usize| {
        reply(
            200,
            "",
            &format!(
                r#"{{"bucket":"test-bucket","name":"work/本/{name}","size":"{size}","generation":"{g}"}}"#
            ),
        )
    };
    let requests = replay(
        vec![
            receipt(HEAD, 1, 2),
            receipt(HEAD, 2, 2),
            receipt(SLOT, 3, 0),
            receipt(SLOT, 4, 3),
            reply(412, "", ""),
            receipt(HEAD, 2, 2),
            receipt(SLOT, 5, 2),
            receipt(HEAD, 6, 1),
        ],
        |g| {
            assert_eq!(g.put(HEAD, None, b"h1").unwrap(), "1");
            assert_eq!(g.put(HEAD, Some("1"), b"h2").unwrap(), "2");
            assert_eq!(g.put(SLOT, None, &[]).unwrap(), "3");
            assert_eq!(g.put(SLOT, Some("3"), &[0, 1, 255]).unwrap(), "4");
            assert_eq!(g.put(HEAD, Some("1"), b"h3"), Err(Fault::Stale));
            for _ in 0..3 {
                assert_eq!(g.put(HEAD, Some("2"), b"h3"), Err(Fault::Corrupt));
            }
        },
    );
    for (i, (object, generation)) in [("head", 0), ("head", 1), (OBJECT, 0), (OBJECT, 3)]
        .into_iter()
        .enumerate()
    {
        assert!(requests[i].0.starts_with(&format!("POST /upload{ROOT}?uploadType=media&name={PREFIX}{object}&ifGenerationMatch={generation}&")));
    }
    assert!(requests[2].1.is_empty());
    assert_eq!(requests[3].1, [0, 1, 255]);
}

#[test]
fn malformed_partial_and_oversized_responses_never_look_like_an_empty_vault() {
    replay(
        vec![
            reply(200, "", "head"),
            reply(200, "x-goog-generation: 0\r\n", "head"),
            reply(
                200,
                "x-goog-generation: 2\r\nx-goog-generation: 3\r\n",
                "head",
            ),
            reply(200, "x-goog-generation: 2\r\n", ""),
            reply(206, "x-goog-generation: 2\r\n", "part"),
            format!(
                "HTTP/1.1 200 OK\r\nx-goog-generation: 2\r\nContent-Length: {}\r\n\r\n",
                HEAD_LIMIT + 1
            ),
            "HTTP/1.1 200 OK\r\nx-goog-generation: 2\r\nContent-Length: 4\r\n\r\nab".into(),
        ],
        |g| {
            for _ in 0..6 {
                assert_eq!(g.head().unwrap_err(), Fault::Corrupt);
            }
            assert_eq!(g.head().unwrap_err(), Fault::Unavailable);
        },
    );
}

#[test]
fn redirects_are_not_followed_and_http_faults_are_distinct() {
    replay(
        vec![
            reply(302, "Location: /forbidden\r\n", ""),
            reply(503, "", "server failure"),
            reply(401, "", ""),
            reply(403, "", "permission denied"),
            reply(
                403,
                "",
                r#"{"error":{"errors":[{"reason":"quotaExceeded"}]}}"#,
            ),
            reply(429, "", ""),
            reply(507, "", ""),
            reply(412, "", ""),
        ],
        |g| {
            for expected in [
                Fault::Unavailable,
                Fault::Unavailable,
                Fault::Auth,
                Fault::Auth,
                Fault::Quota,
                Fault::Quota,
                Fault::Quota,
                Fault::Stale,
            ] {
                assert_eq!(g.head().unwrap_err(), expected);
            }
        },
    );
}
