//! Loopback-only endpoints shared by the GCS and pack tests.
use anyhow::{Context, Result, ensure};
use percent_encoding::percent_decode_str;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

pub struct Call {
    pub method: String,
    pub route: String,
    pub path: String,
    pub args: BTreeMap<String, String>,
    pub data: Vec<u8>,
}

pub fn decode(s: &str) -> Result<String> {
    Ok(percent_decode_str(s).decode_utf8()?.into_owned())
}

impl Call {
    // The CLI uses a single Content-Length and never supplies credentials
    // for emulator requests. Only accept that subset, up to the fixture limit.
    fn read(stream: &mut TcpStream, max: usize) -> Result<Self> {
        let limit = Some(Duration::from_secs(15));
        stream.set_read_timeout(limit)?;
        stream.set_write_timeout(limit)?;
        Self::parse(stream, max)
    }

    fn parse(stream: &mut (impl Read + Write), max: usize) -> Result<Self> {
        let mut reader = BufReader::new(stream);
        let mut head = Vec::new();
        let mut limited = reader.by_ref().take(16 * 1024);
        while !head.ends_with(b"\r\n\r\n") {
            ensure!(
                limited.read_until(b'\n', &mut head)? != 0,
                "incomplete or oversize headers"
            );
        }
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers);
        ensure!(req.parse(&head)?.is_complete(), "invalid request");
        let method = req.method.context("missing method")?.to_owned();
        let route = req.path.context("missing path")?.to_owned();
        ensure!(
            route.starts_with('/') && !route.starts_with("//"),
            "unexpected request"
        );
        let mut size = None;
        let mut expect_continue = false;
        for h in req.headers.iter() {
            match h.name.to_ascii_lowercase().as_str() {
                "authorization" | "transfer-encoding" => anyhow::bail!("unexpected request header"),
                "content-length" => {
                    ensure!(size.is_none(), "repeated content length");
                    size = Some(std::str::from_utf8(h.value)?.parse::<usize>()?);
                }
                "expect" => {
                    ensure!(
                        h.value.eq_ignore_ascii_case(b"100-continue"),
                        "unexpected expectation"
                    );
                    expect_continue = true;
                }
                _ => {}
            }
        }
        let (path, query) = route.split_once('?').unwrap_or((&route, ""));
        let mut args = BTreeMap::new();
        for pair in query.split('&').filter(|v| !v.is_empty()) {
            let (key, val) = pair.split_once('=').context("invalid query")?;
            ensure!(
                args.insert(decode(key)?, decode(&val.replace('+', " "))?)
                    .is_none(),
                "repeated query parameter"
            );
        }
        let size = size.unwrap_or_default();
        ensure!(size <= max, "oversize request");
        if expect_continue {
            reader
                .get_mut()
                .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }
        let mut data = vec![0; size];
        reader.read_exact(&mut data)?;
        Ok(Self {
            method,
            path: path.to_owned(),
            route,
            args,
            data,
        })
    }
}

#[derive(Default)]
pub struct Reply {
    pub status: u16,
    pub data: Vec<u8>,
    pub generation: Option<u64>,
    pub content_type: Option<String>,
}
impl Reply {
    pub fn status(status: u16) -> Self {
        Self {
            status,
            ..Self::default()
        }
    }
    pub fn json(doc: Value) -> Self {
        Self {
            data: doc.to_string().into_bytes(),
            content_type: Some("application/json".into()),
            ..Self::status(200)
        }
    }
    pub fn object(generation: u64, data: Vec<u8>) -> Self {
        Self {
            data,
            generation: Some(generation),
            ..Self::status(200)
        }
    }
    /// Drop a connection after the write was committed, before any response.
    pub fn disconnect() -> Self {
        Self::default()
    }
    fn send(self, stream: &mut impl Write) -> std::io::Result<()> {
        if self.status == 0 {
            return Ok(());
        }
        let mut response = BufWriter::new(stream);
        write!(
            response,
            "HTTP/1.1 {} Response\r\nConnection: close\r\n",
            self.status
        )?;
        if self.status != 204 {
            write!(response, "Content-Length: {}\r\n", self.data.len())?;
        }
        if let Some(n) = self.generation {
            write!(response, "x-goog-generation: {n}\r\n")?;
        }
        if let Some(content) = self.content_type {
            write!(response, "Content-Type: {content}\r\n")?;
        }
        response.write_all(b"\r\n")?;
        response.write_all(&self.data)?;
        response.flush()
    }
}

pub struct Loopback {
    pub address: String,
    stop: Arc<AtomicBool>,
    workers: Vec<thread::JoinHandle<()>>,
    errors: Arc<Mutex<Vec<String>>>,
}
impl Loopback {
    pub fn start(
        max: usize,
        service: impl Fn(Call) -> Result<Reply> + Send + Sync + 'static,
    ) -> Result<Self> {
        let server = Arc::new(TcpListener::bind("127.0.0.1:0")?);
        let socket = server.local_addr()?;
        let service = Arc::new(service);
        let mut endpoint = Self {
            address: socket.to_string(),
            stop: Arc::new(AtomicBool::new(false)),
            workers: vec![],
            errors: Arc::default(),
        };
        for _ in 0..4 {
            let (server, stop, service, errors) = (
                server.clone(),
                endpoint.stop.clone(),
                service.clone(),
                endpoint.errors.clone(),
            );
            endpoint.workers.push(thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    let mut stream = match server.accept() {
                        Ok((s, _)) => s,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) => {
                            errors.lock().unwrap().push(e.to_string());
                            break;
                        }
                    };
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let reply = match Call::read(&mut stream, max).and_then(&*service) {
                        Ok(reply) => reply,
                        Err(err) => {
                            errors.lock().unwrap().push(format!("{err:#}"));
                            Reply::status(400)
                        }
                    };
                    // Each connection handles one request. A killed client
                    // may already have closed its end of the stream.
                    let _ = reply.send(&mut stream);
                }
            }));
        }
        Ok(endpoint)
    }
    pub fn check(&self) -> Result<()> {
        let errors = self.errors.lock().unwrap();
        ensure!(errors.is_empty(), "loopback errors: {errors:?}");
        ensure!(
            !self.workers.iter().any(thread::JoinHandle::is_finished),
            "loopback worker stopped"
        );
        Ok(())
    }
}
impl Drop for Loopback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wake each worker blocked in accept without polling when idle.
        for _ in &self.workers {
            let _ = TcpStream::connect(&self.address);
        }
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn request(bytes: &[u8]) -> Result<Call> {
        Call::parse(&mut Cursor::new(bytes.to_vec()), 4)
    }

    #[test]
    fn uploads_preserve_raw_route_and_binary_body() -> Result<()> {
        let route = "/upload?name=a%2Fb%2B+c&ifGenerationMatch=0";
        let mut bytes = format!("POST {route} HTTP/1.1\r\nContent-Length: 4\r\n\r\n").into_bytes();
        bytes.extend([0, 10, 13, 255]);
        let call = request(&bytes)?;
        assert_eq!(call.route, route);
        assert_eq!(call.args["name"], "a/b+ c");
        assert_eq!(call.data, [0, 10, 13, 255]);
        Ok(())
    }

    #[test]
    fn reject_unexpected_requests_before_forwarding() {
        for header in [
            "Authorization: test",
            "Transfer-Encoding: chunked",
            "Content-Length: 5",
            "Content-Length: 0\r\nContent-Length: 0",
            "Content-Length: 1",
        ] {
            let invalid = format!("POST / HTTP/1.1\r\n{header}\r\n\r\n");
            assert!(request(invalid.as_bytes()).is_err());
        }
        for route in ["//example.invalid", "http://example.invalid/", "/?a=1&a=2"] {
            let invalid = format!("GET {route} HTTP/1.1\r\n\r\n");
            assert!(request(invalid.as_bytes()).is_err());
        }
    }

    #[test]
    fn dropped_reply_sends_no_headers_or_data() -> Result<()> {
        let mut wire = vec![];
        Reply::disconnect().send(&mut wire)?;
        assert!(wire.is_empty());
        Reply::object(42, b"body".to_vec()).send(&mut wire)?;
        let text = std::str::from_utf8(&wire)?;
        assert!(text.contains("x-goog-generation: 42\r\n"));
        assert!(text.ends_with("\r\n\r\nbody"));
        Ok(())
    }
}
