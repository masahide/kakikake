use super::{Fault, MAX_BODY, MAX_HEAD, Objects, Repo};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

const MAX_TREE: usize = 32 * 1024 * 1024;

pub(super) struct Snapshot {
    pub(super) revision: String,
    pub(super) parent: Option<String>,
    pub(super) objects: Objects,
    pub(super) head: String,
}

pub(super) fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(super) fn valid_name(name: &str) -> bool {
    name.split_once('/')
        .is_some_and(|(dir, file)| hex(dir, 2) && hex(file, 32))
}

pub(super) fn oid(value: &str) -> Result<String, Fault> {
    if hex(value, 40) && value.bytes().any(|b| b != b'0') {
        Ok(value.to_owned())
    } else {
        Err(Fault::Corrupt)
    }
}

pub(super) fn text(raw: &[u8]) -> Result<&str, Fault> {
    std::str::from_utf8(raw).map_err(|_| Fault::Corrupt)
}

pub(super) fn single_oid(raw: &[u8]) -> Result<String, Fault> {
    oid(text(raw)?.trim_ascii_end())
}

fn entries(revision: String, parent: Option<String>, raw: &[u8]) -> Result<Snapshot, Fault> {
    let mut objects = Objects::new();
    let mut dirs = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut head = None;
    for row in text(raw)?
        .strip_suffix('\0')
        .ok_or(Fault::Corrupt)?
        .split('\0')
    {
        let (meta, name) = row.split_once('\t').ok_or(Fault::Corrupt)?;
        let mut fields = meta.split_ascii_whitespace();
        let mode = fields.next();
        let kind = fields.next();
        let id = oid(fields.next().ok_or(Fault::Corrupt)?)?;
        let size = fields.next().ok_or(Fault::Corrupt)?;
        if fields.next().is_some() {
            return Err(Fault::Corrupt);
        }
        match (mode, kind) {
            (Some("040000"), Some("tree")) if hex(name, 2) && size == "-" && dirs.insert(name) => {}
            (Some("100644"), Some("blob")) => {
                let len = size.parse::<usize>().map_err(|_| Fault::Corrupt)?;
                let limit = if name == "head" { MAX_HEAD } else { MAX_BODY };
                if len == 0 || len > limit {
                    return Err(Fault::Corrupt);
                }
                if name == "head" && head.is_none() {
                    head = Some(id);
                } else if valid_name(name) && objects.insert(name.to_owned(), id).is_none() {
                    used.insert(&name[..2]);
                } else {
                    return Err(Fault::Corrupt);
                }
            }
            _ => return Err(Fault::Corrupt),
        }
    }
    // -t で空のディレクトリも検出する。通常ファイル以外は上で拒否済み。
    if used != dirs {
        return Err(Fault::Corrupt);
    }
    Ok(Snapshot {
        revision,
        parent,
        head: head.ok_or(Fault::Corrupt)?,
        objects,
    })
}

impl Repo {
    pub(super) fn snapshot(&self, revision: String) -> Result<Snapshot, Fault> {
        // shallow 境界でも実際の parent を調べるため、履歴をたどらずコミット自体を読む。
        let commit = self.git(&["cat-file", "commit", &revision], &[], 16 * 1024)?;
        let (header, _) = text(&commit)?.split_once("\n\n").ok_or(Fault::Corrupt)?;
        let mut lines = header.lines();
        let tree = oid(lines
            .next()
            .and_then(|s| s.strip_prefix("tree "))
            .ok_or(Fault::Corrupt)?)?;
        let mut parent = None;
        for line in lines {
            if let Some(value) = line.strip_prefix("parent ") {
                if parent.replace(oid(value)?).is_some() {
                    return Err(Fault::Corrupt);
                }
            } else if line.starts_with("tree ") {
                return Err(Fault::Corrupt);
            }
        }
        let raw = self.git(&["ls-tree", "-rtzl", "--full-tree", &tree], &[], MAX_TREE)?;
        entries(revision, parent, &raw)
    }

    pub(super) fn store_blob(&self, bytes: &[u8]) -> Result<String, Fault> {
        let id =
            single_oid(&self.git(&["hash-object", "-w", "--no-filters", "--stdin"], bytes, 64)?)?;
        if self.git(&["cat-file", "blob", &id], &[], bytes.len())? != bytes {
            return Err(Fault::Corrupt);
        }
        Ok(id)
    }

    /// 先頭2桁ごとのツリーを一括で作り、head と合わせてルートを作る。
    fn root_tree(&self, head: &str, objects: &Objects) -> Result<String, Fault> {
        let mut trees = BTreeMap::<&str, String>::new();
        for (name, value) in objects {
            if !valid_name(name) {
                return Err(Fault::Invalid);
            }
            let dir = trees.entry(&name[..2]).or_default();
            write!(dir, "100644 blob {}\t{}\0", oid(value)?, &name[3..]).unwrap();
        }
        let mut root = format!("100644 blob {head}\thead\0");
        if !trees.is_empty() {
            let mut input = String::new();
            for group in trees.values() {
                input.push_str(group);
                input.push('\0');
            }
            let raw = self.git(&["mktree", "--batch", "-z"], input.as_bytes(), 256 * 42)?;
            let mut ids = text(&raw)?.split_terminator(['\0', '\n']);
            for prefix in trees.keys() {
                let id = oid(ids.next().ok_or(Fault::Corrupt)?)?;
                write!(root, "040000 tree {id}\t{prefix}\0").unwrap();
            }
            if ids.next().is_some() {
                return Err(Fault::Corrupt);
            }
        }
        single_oid(&self.git(&["mktree", "-z"], root.as_bytes(), 64)?)
    }

    pub(super) fn commit(
        &self,
        parent: Option<&str>,
        head: &[u8],
        objects: &Objects,
    ) -> Result<Snapshot, Fault> {
        let blob = self.store_blob(head)?;
        let tree = self.root_tree(&blob, objects)?;
        let mut args = vec!["commit-tree", &tree];
        if let Some(id) = parent {
            args.extend(["-p", id]);
        }
        let revision = single_oid(&self.git(&args, b"Kakikake sync\n", 64)?)?;
        let candidate = self.snapshot(revision)?;
        if candidate.parent.as_deref() != parent
            || candidate.head != blob
            || candidate.objects != *objects
        {
            return Err(Fault::Corrupt);
        }
        Ok(candidate)
    }
}
