fn recovery_audit(v: &Vault) -> Result<()> {
    let s = &v.state;
    assert!(s.settings.remote.is_none());
    let integrity: String = v.db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    let foreign: i64 =
        v.db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })?;
    let w = &s.writes["recovery-q1"];
    let observed = if let Some(id) = &w.observed {
        assert!(id != &w.h.id && s.entry(id).is_none());
        let blob = |key: &str| {
            v.db.query_row("SELECT sealed FROM body WHERE id=?1", [key], |r| {
                r.get::<_, Vec<u8>>(0)
            })
        };
        let clear = v.raw(id)?;
        let sealed = blob(id)?;
        assert!(sealed != clear && sealed != blob(&w.h.id)?);
        Some(digest(&clear))
    } else {
        None
    };
    let mut entries = Vec::new();
    for e in &s.versions {
        entries.push(serde_json::json!({
            "ref": e.h.id, "file": e.h.file, "parents": e.h.parents,
            "digest": digest(&v.bytes(&e.h)?), "private": e.private, "renamed": e.h.path == "moved.md",
            "eligible": super::sync::transfer::eligible(s, e), "sent": e.sent.is_some()
        }));
    }
    let summary = serde_json::json!({
        "integrity": integrity, "foreign": foreign,
        "step": w.step, "reserved": w.h.id, "file": w.h.file,
        "parents": w.h.parents, "planned": digest(&v.bytes(&w.h)?),
        "observed": observed, "entries": entries, "bound": w.identity.is_some(),
        "number": w.identity.as_deref().map(|id| digest(super::fs::file_number(id).as_bytes())),
        "seen_number": w.observed_identity.as_deref().map(|id| digest(super::fs::file_number(id).as_bytes())),
        "observed_identity": w.observed_identity.is_some(), "private": w.private,
        "generation": s.settings.generation, "planned_generation": w.generation,
        "candidates": s.candidates.values().flatten().count(),
        "local_only": s.settings.remote.is_none(), "writes": s.writes.len()
    });
    let out = std::fs::File::create_new("audit.json")?;
    serde_json::to_writer(out, &summary)?;
    Ok(())
}
