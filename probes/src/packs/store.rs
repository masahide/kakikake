//! An in-memory JSON API subset. Generation checks and mutations share one lock.
//! Hooks run outside that lock, so they can coordinate two concurrent clients.
use crate::http::{Call, Loopback, Reply, decode};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

pub const PREFIX: &str = "pack-test/";
pub const HEAD: &str = "pack-test/head";
const ROUTE: &str = "/storage/v1/b/probe-local/o";
const MAX: usize = 32 * 1024 * 1024;

type Callback = Arc<dyn Fn(&Store, &str) -> Result<Option<Reply>> + Send + Sync>;
struct Hook {
    op: &'static str,
    after: bool,
    left: usize,
    callback: Callback,
}

#[derive(Default)]
struct State {
    objects: BTreeMap<String, (u64, Vec<u8>)>,
    generation: u64,
    counts: BTreeMap<String, usize>,
    sizes: Vec<usize>,
    hook: Option<Hook>,
}

#[derive(Clone, Default)]
pub struct Store(Arc<Mutex<State>>);

impl Store {
    pub fn serve(&self) -> Result<Loopback> {
        let server = self.clone();
        Loopback::start(MAX, move |req| server.handle(req))
    }
    pub fn hook(
        &self,
        op: &'static str,
        after: bool,
        times: usize,
        callback: impl Fn(&Store, &str) -> Result<Option<Reply>> + Send + Sync + 'static,
    ) -> Result<()> {
        ensure!(times > 0, "a fault must have at least one invocation");
        let mut s = self.0.lock().unwrap();
        ensure!(s.hook.is_none(), "previous fault did not fire");
        s.hook = Some(Hook {
            op,
            after,
            left: times,
            callback: Arc::new(callback),
        });
        Ok(())
    }
    pub fn check(&self) -> Result<()> {
        ensure!(self.0.lock().unwrap().hook.is_none(), "pending HTTP fault");
        Ok(())
    }
    pub fn clear(&self) {
        let mut s = self.0.lock().unwrap();
        s.counts.clear();
        s.sizes.clear();
    }
    pub fn sizes(&self) -> Vec<usize> {
        self.0.lock().unwrap().sizes.clone()
    }
    pub fn count(&self, op: &str) -> usize {
        self.0.lock().unwrap().counts.get(op).copied().unwrap_or(0)
    }
    pub fn counts(&self) -> BTreeMap<String, usize> {
        self.0.lock().unwrap().counts.clone()
    }
    pub fn snapshot(&self) -> super::Snapshot {
        self.0
            .lock()
            .unwrap()
            .objects
            .iter()
            .map(|(n, (g, b))| (n[PREFIX.len()..].into(), (g.to_string(), b.len())))
            .collect()
    }
    pub fn read(&self, name: &str) -> Result<(u64, Vec<u8>)> {
        self.0
            .lock()
            .unwrap()
            .objects
            .get(name)
            .cloned()
            .context("missing test object")
    }
    fn intercept(&self, op: &str, after: bool, name: &str) -> Result<Option<Reply>> {
        let callback = {
            let mut s = self.0.lock().unwrap();
            let Some(h) = s.hook.as_mut().filter(|h| h.op == op && h.after == after) else {
                return Ok(None);
            };
            let callback = h.callback.clone();
            h.left -= 1;
            if h.left == 0 {
                s.hook = None;
            }
            callback
        };
        callback(self, name)
    }
    fn handle(&self, req: Call) -> Result<Reply> {
        if req.method == "GET" && req.path == ROUTE {
            let mut s = self.0.lock().unwrap();
            *s.counts.entry("list".into()).or_default() += 1;
            let prefix = req.args.get("prefix").context("list prefix")?;
            let items: Vec<_> = s
                .objects
                .keys()
                .filter(|n| n.starts_with(prefix))
                .take(1)
                .map(|name| json!({"name":name}))
                .collect();
            return Ok(Reply::json(json!({"kind":"storage#objects","items":items})));
        }
        let name = if req.method == "POST" && req.path == format!("/upload{ROUTE}") {
            req.args.get("name").context("upload name")?.clone()
        } else {
            decode(
                req.path
                    .strip_prefix(ROUTE)
                    .and_then(|s| s.strip_prefix('/'))
                    .context("object URL")?,
            )?
        };
        ensure!(name.starts_with(PREFIX), "invalid object prefix");
        let which = if req.method == "POST" && req.data.is_empty() {
            "reserve"
        } else if name == HEAD {
            "head"
        } else {
            "body"
        };
        let op = format!("{}_{which}", req.method);
        *self.0.lock().unwrap().counts.entry(op.clone()).or_default() += 1;
        if let Some(reply) = self.intercept(&op, false, &name)? {
            return Ok(reply);
        }
        let expected = || -> Result<u64> {
            Ok(req
                .args
                .get("ifGenerationMatch")
                .context("generation precondition")?
                .parse()?)
        };
        if req.method == "POST" {
            let size = req.data.len();
            let generation = {
                let mut s = self.0.lock().unwrap();
                if s.objects.get(&name).map_or(0, |o| o.0) != expected()? {
                    return Ok(Reply::status(412));
                }
                s.generation += 1;
                let generation = s.generation;
                s.objects.insert(name.clone(), (generation, req.data));
                generation
            };
            if let Some(reply) = self.intercept(&op, true, &name)? {
                return Ok(reply);
            }
            return Ok(Reply::json(json!({
                "name": name, "bucket": "probe-local",
                "generation": generation.to_string(), "size": size.to_string()
            })));
        }
        let mut s = self.0.lock().unwrap();
        let Some((generation, bytes)) = s.objects.get(&name) else {
            return Ok(Reply::status(404));
        };
        if let Some(g) = req.args.get("generation")
            && (generation.to_string() != *g || *generation != expected()?)
        {
            return Ok(Reply::status(412));
        }
        if req.method == "DELETE" {
            if *generation != expected()? {
                return Ok(Reply::status(412));
            }
            s.objects.remove(&name);
            return Ok(Reply::status(204));
        }
        ensure!(req.method == "GET", "unexpected method");
        let reply = Reply::object(*generation, bytes.clone());
        if name != HEAD {
            s.sizes.push(reply.data.len());
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upload(expected: u64, data: &[u8]) -> Call {
        let path = format!("/upload{ROUTE}");
        Call {
            method: "POST".into(),
            route: path.clone(),
            path,
            args: BTreeMap::from([
                ("name".into(), HEAD.into()),
                ("ifGenerationMatch".into(), expected.to_string()),
            ]),
            data: data.to_vec(),
        }
    }

    #[test]
    fn writers_cannot_both_replace_the_same_generation() -> Result<()> {
        let store = Store::default();
        assert_eq!(store.handle(upload(0, b"initial"))?.status, 200);
        let (generation, _) = store.read(HEAD)?;
        let mut statuses = std::thread::scope(|scope| {
            [b"a", b"b"]
                .map(|body| scope.spawn(|| store.handle(upload(generation, body))))
                .map(|t| t.join().unwrap().unwrap().status)
        });
        statuses.sort();
        assert_eq!(statuses, [200, 412]);
        assert_eq!(store.read(HEAD)?.0, generation + 1);
        assert_eq!(store.count("POST_head"), 3);
        Ok(())
    }

    #[test]
    fn faults_distinguish_failed_and_committed_writes() -> Result<()> {
        let store = Store::default();
        store.hook("POST_head", false, 1, |_, _| Ok(Some(Reply::status(507))))?;
        assert!(store.check().is_err());
        assert_eq!(store.handle(upload(0, b"initial"))?.status, 507);
        assert!(store.read(HEAD).is_err());
        store.check()?;
        store.hook("POST_head", true, 1, |s, name| {
            assert_eq!(s.read(name)?.1, b"initial");
            Ok(Some(Reply::disconnect()))
        })?;
        assert_eq!(store.handle(upload(0, b"initial"))?.status, 0);
        assert_eq!(store.handle(upload(0, b"retry"))?.status, 412);
        assert_eq!(store.read(HEAD)?.1, b"initial");
        store.check()
    }
}
