use super::PREFIX;
use crate::{
    cli::{command, terminate},
    http::{Loopback, Reply},
};
use anyhow::{Context, Result, bail, ensure};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    net::TcpListener,
    path::Path,
    process::{Child, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

pub struct Emulator {
    _process: Process,
    pub bucket: Bucket,
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = terminate(&mut self.0);
    }
}

#[derive(Clone)]
pub struct Bucket {
    pub address: String,
    pub name: String,
    base: String,
    agent: ureq::Agent,
}

impl Emulator {
    pub fn start(server: &Path, dir: &Path) -> Result<Self> {
        let addr = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
        let mut child = Process(
            command(server, dir, false)
                .args([
                    "-host",
                    "127.0.0.1",
                    "-port",
                    &addr.port().to_string(),
                    "-scheme",
                    "http",
                    "-backend",
                    "memory",
                    "-log-level",
                    "error",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .context("start fake-gcs-server")?,
        );
        let name = format!("probe-{}-{}", std::process::id(), addr.port());
        let bucket = Bucket {
            address: addr.to_string(),
            base: format!("/storage/v1/b/{name}/o"),
            name,
            agent: ureq::Agent::config_builder()
                .proxy(None)
                .max_redirects(0)
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(5)))
                .build()
                .into(),
        };
        let body = json!({"name":bucket.name}).to_string();
        for _ in 0..100 {
            ensure!(child.0.try_wait()?.is_none(), "emulator exited");
            let result = bucket.request(
                "POST",
                "/storage/v1/b?project=probe",
                body.as_bytes(),
                "application/json",
            );
            match result {
                Ok(reply) => {
                    ensure!(
                        (200..300).contains(&reply.status),
                        "create bucket: {}",
                        reply.status
                    );
                    return Ok(Self {
                        _process: child,
                        bucket,
                    });
                }
                Err(err) => match err.downcast_ref::<ureq::Error>() {
                    Some(ureq::Error::Io(io))
                        if io.kind() == std::io::ErrorKind::ConnectionRefused =>
                    {
                        thread::sleep(Duration::from_millis(50));
                    }
                    _ => return Err(err),
                },
            }
        }
        bail!("emulator not ready")
    }
}

fn encode(s: &str) -> String {
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}
pub type Objects = BTreeSet<(String, u64)>;

impl Bucket {
    fn request(&self, method: &str, route: &str, data: &[u8], kind: &str) -> Result<Reply> {
        let url = format!("http://{}{route}", self.address);
        let mut response = match method {
            "POST" => self
                .agent
                .post(&url)
                .header("Content-Type", kind)
                .send(data)?,
            "GET" => self.agent.get(&url).call()?,
            "DELETE" => self.agent.delete(&url).call()?,
            _ => bail!("unexpected method"),
        };
        let headers = response.headers();
        let generation = headers
            .get("x-goog-generation")
            .map(|h| h.to_str()?.parse().map_err(anyhow::Error::from))
            .transpose()?;
        let content_type = headers
            .get("content-type")
            .map(|v| v.to_str().map(str::to_owned))
            .transpose()?;
        Ok(Reply {
            status: response.status().as_u16(),
            generation,
            content_type,
            data: response.body_mut().read_to_vec()?,
        })
    }

    pub fn list(&self) -> Result<Objects> {
        let mut result = Objects::new();
        let first = format!("{}?prefix={}", self.base, encode(PREFIX));
        let mut route = first.clone();
        loop {
            let reply = self.request("GET", &route, &[], "")?;
            ensure!(reply.status == 200, "list objects {}", reply.status);
            let doc: Value = serde_json::from_slice(&reply.data)?;
            if let Some(items) = doc["items"].as_array() {
                for item in items {
                    result.insert((
                        item["name"].as_str().context("object name")?.into(),
                        item["generation"].as_str().context("generation")?.parse()?,
                    ));
                }
            }
            let Some(token) = doc["nextPageToken"].as_str().filter(|t| !t.is_empty()) else {
                return Ok(result);
            };
            route = format!("{first}&pageToken={}", encode(token));
        }
    }

    pub fn read(&self, name: &str) -> Result<(u64, Vec<u8>)> {
        let reply = self.request(
            "GET",
            &format!("{}/{}?alt=media", self.base, encode(name)),
            &[],
            "",
        )?;
        ensure!(reply.status == 200, "read object {}", reply.status);
        Ok((reply.generation.context("generation")?, reply.data))
    }

    pub fn put(&self, name: &str, data: &[u8], expected: u64) -> Result<u64> {
        let route = format!(
            "/upload{}?uploadType=media&name={}&ifGenerationMatch={expected}",
            self.base,
            encode(name)
        );
        let reply = self.request("POST", &route, data, "application/octet-stream")?;
        ensure!(reply.status == 200, "write object {}", reply.status);
        let obj: Value = serde_json::from_slice(&reply.data)?;
        Ok(obj["generation"].as_str().context("generation")?.parse()?)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Fault {
    Full,
    AfterPublish,
}

pub struct Controlled {
    pub listener: Loopback,
    pending: Arc<Mutex<Option<Fault>>>,
}
impl Controlled {
    pub fn new(bucket: &Bucket) -> Result<Self> {
        let bucket = bucket.clone();
        let pending = Arc::new(Mutex::new(None));
        let state = pending.clone();
        let listener = Loopback::start(1024 * 1024, move |req| {
            let upload = req.method == "POST";
            if upload {
                ensure!(
                    req.path == format!("/upload{}", bucket.base),
                    "unexpected upload path"
                );
            } else {
                ensure!(
                    req.path == bucket.base || req.path.starts_with(&format!("{}/", bucket.base)),
                    "unexpected bucket"
                );
            }
            let head = upload
                && req
                    .args
                    .get("name")
                    .is_some_and(|n| n == &format!("{PREFIX}head"));
            let take = |fault| state.lock().unwrap().take_if(|f| *f == fault).is_some();
            if upload && !head && take(Fault::Full) {
                return Ok(Reply::status(507));
            }
            let reply = bucket.request(
                &req.method,
                &req.route,
                &req.data,
                "application/octet-stream",
            )?;
            if head && (200..300).contains(&reply.status) && take(Fault::AfterPublish) {
                return Ok(Reply::status(503));
            }
            Ok(reply)
        })?;
        Ok(Self { listener, pending })
    }
    pub fn arm(&self, fault: Fault) -> Result<()> {
        self.check()?;
        *self.pending.lock().unwrap() = Some(fault);
        Ok(())
    }
    pub fn check(&self) -> Result<()> {
        self.listener.check()?;
        ensure!(self.pending.lock().unwrap().is_none(), "fault did not run");
        Ok(())
    }
}
