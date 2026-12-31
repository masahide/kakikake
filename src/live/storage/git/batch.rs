//! まとめて渡すのは Git の blob レコードだけ。暗号文の境界はバイト数で指定する。

use super::{Fault, Git, MAX_BODY, Objects, Repo, oid, text};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

const ITEMS: usize = 256;
const WRITE_BYTES: usize = 32 * 1024 * 1024;
const READ_BYTES: usize = 64 * 1024 * 1024;

impl Git {
    pub fn put_many(&mut self, blobs: &[(String, Vec<u8>)]) -> Result<Objects, Fault> {
        if blobs.len() > ITEMS {
            return Err(Fault::Quota);
        }
        if let [(name, data)] = blobs {
            return Ok(Objects::from([(name.clone(), self.put(name, data)?)]));
        }
        let mut seen = BTreeSet::new();
        let mut total = 0;
        let mut objects = Objects::new();
        let mut new = Vec::new();
        for (name, data) in blobs {
            if !seen.insert(name) {
                return Err(Fault::Invalid);
            }
            if let Some(id) = self.check_put(name, data)? {
                objects.insert(name.clone(), id.clone());
            } else {
                new.push((name, data));
            }
            total += data.len();
            if total > WRITE_BYTES {
                return Err(Fault::Quota);
            }
        }
        if !new.is_empty() {
            let mut input = Vec::with_capacity(total + new.len() * 64);
            for (index, (_, data)) in new.iter().enumerate() {
                let mark = index + 1;
                writeln!(input, "blob\nmark :{mark}\ndata {}", data.len()).unwrap();
                input.extend_from_slice(data);
                writeln!(input, "\nget-mark :{mark}").unwrap();
            }
            input.extend_from_slice(b"done\n");
            let raw = self
                .repo
                .git(&["fast-import", "--quiet", "--done"], &input, 42 * ITEMS)?;
            let mut ids = text(&raw)?.lines();
            for (name, _) in &new {
                let id = oid(ids.next().ok_or(Fault::Corrupt)?)?;
                objects.insert((*name).clone(), id);
            }
            if ids.next().is_some() {
                return Err(Fault::Corrupt);
            }
        }
        let readback = self.repo.blobs(&objects)?;
        if blobs
            .iter()
            .any(|(name, data)| readback.get(name) != Some(data))
        {
            return Err(Fault::Corrupt);
        }
        for (name, data) in new {
            self.staged
                .insert(name.clone(), (objects[name].clone(), data.len()));
        }
        Ok(objects)
    }

    pub fn read_many(&mut self, objects: &Objects) -> Result<BTreeMap<String, Vec<u8>>, Fault> {
        if objects.len() > ITEMS {
            return Err(Fault::Quota);
        }
        if objects.len() == 1
            && let Some((name, id)) = objects.first_key_value()
        {
            return Ok(BTreeMap::from([(name.clone(), self.read(name, id)?)]));
        }
        for (name, value) in objects {
            self.check_read(name, value)?;
        }
        self.repo.blobs(objects)
    }
}

impl Repo {
    fn blobs(&self, objects: &Objects) -> Result<BTreeMap<String, Vec<u8>>, Fault> {
        if objects.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut input = Vec::with_capacity(objects.len() * 41);
        for id in objects.values() {
            writeln!(input, "{id}").unwrap();
        }
        let raw = self.git(
            &["cat-file", "--batch"],
            &input,
            READ_BYTES + objects.len() * 64,
        )?;
        decode(objects, &raw)
    }
}

fn decode(objects: &Objects, mut stream: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, Fault> {
    let mut total = 0;
    let mut chunks = BTreeMap::new();
    for (name, value) in objects {
        let header = stream
            .iter()
            .position(|&b| b == b'\n')
            .ok_or(Fault::Corrupt)?;
        let mut fields = text(&stream[..header])?.split(' ');
        if fields.next() != Some(value) || fields.next() != Some("blob") {
            return Err(Fault::Corrupt);
        }
        let len = fields
            .next()
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or(Fault::Corrupt)?;
        if fields.next().is_some() || !(1..=MAX_BODY).contains(&len) {
            return Err(Fault::Corrupt);
        }
        total += len;
        if total > READ_BYTES {
            return Err(Fault::Quota);
        }
        let (body, rest) = stream[header + 1..]
            .split_at_checked(len)
            .ok_or(Fault::Corrupt)?;
        stream = rest.strip_prefix(b"\n").ok_or(Fault::Corrupt)?;
        chunks.insert(name.clone(), body.to_owned());
    }
    if !stream.is_empty() {
        return Err(Fault::Corrupt);
    }
    Ok(chunks)
}
