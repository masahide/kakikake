-- Executable subset of the local design. One private database per device and Vault.
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = FULL;
PRAGMA secure_delete = ON;
PRAGMA temp_store = MEMORY;

CREATE TABLE IF NOT EXISTS settings (
    id INTEGER PRIMARY KEY CHECK (id=1),
    scope_epoch INTEGER NOT NULL
) STRICT;
INSERT OR IGNORE INTO settings VALUES(1,0);

CREATE TABLE IF NOT EXISTS files (
    fid TEXT PRIMARY KEY NOT NULL,
    binding BLOB,
    included INTEGER NOT NULL DEFAULT 1 CHECK (included IN (0,1)),
    state TEXT NOT NULL DEFAULT 'live'
        CHECK (state IN ('live', 'stopped', 'isolated', 'purged'))
) STRICT;

CREATE TABLE IF NOT EXISTS versions (
    seq INTEGER PRIMARY KEY,
    ref TEXT UNIQUE NOT NULL,
    fid TEXT NOT NULL REFERENCES files(fid),
    packet BLOB NOT NULL,
    policy TEXT NOT NULL CHECK (policy IN ('pending','held','failed','ok','pruned')),
    cloud TEXT NOT NULL CHECK (cloud IN ('pending','unconfirmed','held','sent','excluded')),
    UNIQUE (fid,ref)
) STRICT;

CREATE TABLE IF NOT EXISTS links (
    fid TEXT NOT NULL,
    child TEXT NOT NULL,
    parent TEXT NOT NULL,
    direct INTEGER NOT NULL CHECK (direct IN (0,1)),
    PRIMARY KEY (child,parent),
    FOREIGN KEY (fid,child) REFERENCES versions(fid,ref) ON DELETE CASCADE,
    FOREIGN KEY (fid,parent) REFERENCES versions(fid,ref) ON DELETE CASCADE
) STRICT;

CREATE TRIGGER IF NOT EXISTS older_parent BEFORE INSERT ON links
WHEN (SELECT seq FROM versions WHERE ref=NEW.child)
  <= (SELECT seq FROM versions WHERE ref=NEW.parent)
BEGIN
    SELECT RAISE(ABORT, 'non_topological_edge');
END;

CREATE TABLE IF NOT EXISTS writes (
    request TEXT PRIMARY KEY NOT NULL,
    fid TEXT NOT NULL REFERENCES files(fid),
    planned TEXT UNIQUE NOT NULL,
    stage TEXT NOT NULL CHECK (stage IN ('prepared','writing','blocked','done','cancelled')),
    plan BLOB,
    CHECK ((stage='cancelled') = (plan IS NULL))
) STRICT;

CREATE UNIQUE INDEX IF NOT EXISTS one_open_write ON writes(fid)
    WHERE stage IN ('prepared','writing','blocked');

CREATE TABLE IF NOT EXISTS quarantines (
    fid TEXT PRIMARY KEY NOT NULL REFERENCES files(fid),
    packet BLOB NOT NULL
) STRICT;

-- Knowing that a successor exists is sufficient to stop a stale append.
CREATE TABLE IF NOT EXISTS announced (
    fid TEXT NOT NULL REFERENCES files(fid),
    ref TEXT PRIMARY KEY NOT NULL
) STRICT;

-- An unclassified replacement may be a new document. It has no published version ID.
CREATE TABLE IF NOT EXISTS candidates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    fid TEXT NOT NULL REFERENCES files(fid),
    packet BLOB NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS outbox (
    ref TEXT PRIMARY KEY NOT NULL REFERENCES versions(ref) ON DELETE CASCADE,
    reservation BLOB NOT NULL
) STRICT;
