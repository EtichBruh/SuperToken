//! Only the CLI writes vocabulary. Hooks record edit sizes and passive pattern counters.
use crate::{Result, Session, Vocabulary, usage::Usage};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MAX_STATE: usize = 2 * 1024 * 1024;

// Both the hook and the sandboxed CLI need access. Never put the database or
// its locks directly in a shared temp directory.
#[cfg(target_os = "linux")]
fn linux_session_dir() -> Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let uid = rustix::process::geteuid().as_raw();
    let dir = std::env::temp_dir().join(format!("supertoken-{uid}"));
    if !dir.is_absolute() {
        return Err("expected an absolute temporary directory".into());
    }
    if let Err(e) = std::fs::DirBuilder::new().mode(0o700).create(&dir)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(e.to_string());
    }
    let meta = dir.symlink_metadata().map_err(|e| e.to_string())?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(format!(
            "expected a private session directory: {}",
            dir.display()
        ));
    }
    Ok(dir)
}

fn database() -> Result<PathBuf> {
    let dir = match std::env::var_os("SUPERTOKEN_SESSION_DIR") {
        Some(dir) => PathBuf::from(dir),
        #[cfg(target_os = "linux")]
        None => linux_session_dir()?,
        #[cfg(windows)]
        None => std::env::temp_dir(),
        #[cfg(not(any(windows, target_os = "linux")))]
        None => std::env::home_dir().ok_or("missing home directory")?,
    };
    if !dir.is_absolute() {
        return Err("session directory must be absolute".into());
    }
    Ok(dir.join("supertoken-sessions-v1.sqlite3"))
}

fn db_error(err: rusqlite::Error) -> String {
    format!("SuperToken session database: {err}")
}

fn connect(path: &Path, write: bool) -> Result<Connection> {
    connect_timeout(path, write, std::time::Duration::from_secs(3))
}
fn connect_timeout(path: &Path, write: bool, timeout: std::time::Duration) -> Result<Connection> {
    let mode = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NOFOLLOW)
        .map_err(db_error)?;
    db.busy_timeout(timeout).map_err(db_error)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA secure_delete=ON;")
        .map_err(db_error)?;
    Ok(db)
}

// No SQLite transaction spans a tool execution. Serialize only requests sharing
// a session and workspace. OS locks are released even on a process crash.
pub(crate) fn guard(dir: &Path, key: impl std::hash::Hash) -> Result<std::fs::File> {
    use std::hash::{DefaultHasher, Hasher};
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    let path = dir.join(format!("supertoken-{:016x}.lock", hash.finish()));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.lock().map_err(|e| e.to_string())?;
    Ok(file)
}

fn writable(path: &Path) -> Result<Connection> {
    setup(connect(path, true)?)
}

fn setup(db: Connection) -> Result<Connection> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS sessions(
            id TEXT, root TEXT, updated INTEGER, state BLOB, PRIMARY KEY(id,root));
            CREATE TABLE IF NOT EXISTS edits(
            id TEXT, root TEXT, updated INTEGER, markers INTEGER, typed INTEGER, expanded INTEGER,
            PRIMARY KEY(id,root));
            CREATE TABLE IF NOT EXISTS opportunities(
            scope INTEGER PRIMARY KEY, updated INTEGER, reads INTEGER, missed INTEGER,
            tokens INTEGER, blocked INTEGER);
            CREATE TABLE IF NOT EXISTS passive(
            scope INTEGER, pattern INTEGER, updated INTEGER, hits INTEGER, shown INTEGER,
            PRIMARY KEY(scope,pattern));
            CREATE INDEX IF NOT EXISTS passive_expiry ON passive(updated);",
    )
    .map_err(db_error)?;
    Ok(db)
}

// No command, file name, argument or result is persisted by the observer.
// Hash collisions can only merge counters. A hint always uses the current input.
pub(crate) fn fingerprint(value: impl std::hash::Hash) -> i64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish() as i64
}

pub(crate) struct Observer {
    db: Connection,
    scope: i64,
}

#[derive(Default)]
pub(crate) struct Totals {
    pub reads: usize,
    pub missed: usize,
    pub tokens: usize,
    pub blocked: usize,
}

impl Observer {
    // All candidates have already been resolved. No file or child-process work
    // inside this transaction. Each pattern is eligible for a hint only once.
    pub fn record(
        &mut self,
        patterns: &[&str],
        totals: Totals,
        mut announce: impl FnMut(usize, usize) -> bool,
    ) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let scope = self.scope;
        tx.execute("DELETE FROM passive WHERE updated<unixepoch()-86400", [])
            .map_err(db_error)?;
        for (i, pattern) in patterns.iter().enumerate() {
            let key = fingerprint(pattern);
            let hits: Option<i64> = tx
                .query_row(
                    "INSERT INTO passive VALUES (?1,?2,unixepoch(),1,0)
                 ON CONFLICT(scope,pattern) DO UPDATE SET hits=hits+1,updated=unixepoch()
                 WHERE shown=0 RETURNING hits",
                    params![scope, key],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_error)?;
            if let Some(hits) = hits
                && announce(i, hits as usize)
            {
                tx.execute(
                    "UPDATE passive SET shown=1 WHERE scope=?1 AND pattern=?2",
                    params![scope, key],
                )
                .map_err(db_error)?;
            }
        }
        tx.execute("DELETE FROM passive WHERE rowid IN
            (SELECT rowid FROM passive WHERE scope=?1 ORDER BY updated DESC,rowid DESC LIMIT -1 OFFSET 64)",
            [scope]).map_err(db_error)?;
        if totals.reads + totals.blocked > 0 {
            tx.execute(
                "DELETE FROM opportunities WHERE updated<unixepoch()-86400",
                [],
            )
            .map_err(db_error)?;
            tx.execute("INSERT INTO opportunities VALUES (?1,unixepoch(),?2,?3,?4,?5)
                ON CONFLICT(scope) DO UPDATE SET updated=unixepoch(), reads=reads+excluded.reads,
                missed=missed+excluded.missed, tokens=tokens+excluded.tokens, blocked=blocked+excluded.blocked",
                params![scope,totals.reads as i64,totals.missed as i64,totals.tokens as i64,totals.blocked as i64]).map_err(db_error)?;
        }
        tx.commit().map_err(db_error)
    }
}

impl Session {
    pub(crate) fn observer(&mut self, sid: &str) -> Result<Option<Observer>> {
        let db = setup(connect_timeout(
            &database()?,
            true,
            std::time::Duration::from_millis(50),
        )?)?;
        self.restore(&db, sid)?;
        let scope = fingerprint((sid, self.root.to_str().ok_or("invalid path")?));
        Ok((self.usage.threshold > 0).then_some(Observer { db, scope }))
    }

    pub fn valid_session(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 104
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    }

    fn restore(&mut self, db: &Connection, sid: &str) -> Result<()> {
        let saved: Option<Vec<u8>> = db
            .query_row(
                "SELECT state FROM sessions WHERE id=?1 AND root=?2 AND updated>=unixepoch()-86400",
                params![sid, self.root.to_str().ok_or("invalid workspace path")?],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        if let Some(saved) = saved {
            if saved.len() > MAX_STATE {
                return Err("oversized session, use @st session clear".into());
            }
            let state: (Vocabulary, BTreeSet<String>, Usage) = serde_json::from_slice(&saved)
                .map_err(|_| "invalid session, use @st session clear")?;
            (self.memory, self.active, self.usage) = state;
            self.vocab = self.combine(&self.sources)?;
            self.usage.configure(&self.vocab.behavior);
        }
        Ok(())
    }

    pub fn patch_session(root: &Path, sid: Option<&str>) -> Result<Self> {
        let mut session = Self::open(root)?;
        if let Some(id) = sid {
            if !Self::valid_session(id) {
                return Err("invalid session id".into());
            }
            let path = database()?;
            if path.try_exists().map_err(|e| e.to_string())? {
                let db = connect(&path, false)?;
                if db.table_exists(None, "sessions").map_err(db_error)? {
                    session.restore(&db, id)?;
                }
            }
        }
        Ok(session)
    }

    // Called after a successful rewrite. Never count escaped or unchanged lines.
    // These are proposals, not confirmation that the host applied the edit.
    pub fn proposed(&self, sid: &str, counts: [usize; 3]) -> Result<()> {
        if counts[0] == 0 || !Self::valid_session(sid) {
            return Ok(());
        }
        let db = writable(&database()?)?;
        db.execute(
            "INSERT INTO edits VALUES (?1,?2,unixepoch(),?3,?4,?5)
            ON CONFLICT(id,root) DO UPDATE SET updated=unixepoch(),
              markers=excluded.markers+iif(updated>=unixepoch()-86400,markers,0),
              typed=excluded.typed+iif(updated>=unixepoch()-86400,typed,0),
              expanded=excluded.expanded+iif(updated>=unixepoch()-86400,expanded,0)",
            params![
                sid,
                self.root.to_str().ok_or("invalid path")?,
                counts[0] as i64,
                counts[1] as i64,
                counts[2] as i64
            ],
        )
        .map_err(db_error)?;
        Ok(())
    }

    fn readonly(root: &Path, sid: &str, line: &str, reason: String) -> Result<String> {
        let verb = line.split_whitespace().next().unwrap_or("");
        if matches!(
            verb,
            "session"
                | "use"
                | "leave"
                | "bind"
                | "capture"
                | "suggest"
                | "accept"
                | "project"
                | "global"
                | "stats"
        ) {
            return Err(format!("session store unavailable: {reason}"));
        }
        // Never discard existing group restrictions or silently resolve a different word.
        let mut session = Self::patch_session(root, Some(sid))?;
        if let Some(request) = line.strip_prefix("display ") {
            session.display(request)
        } else {
            session.line(line)
        }
    }

    pub fn plugin_line(root: &Path, sid: &str, line: &str) -> Result<String> {
        if !Self::valid_session(sid) || line.len() > 8192 || line.contains('\0') {
            return Err("invalid plugin session or request".into());
        }
        let line = line.trim_start_matches([' ', '\t']);
        if matches!(line.trim(), "help" | "--help" | "-h") {
            return Ok(crate::HELP.into());
        }
        let path = root.canonicalize().map_err(|e| e.to_string())?;
        let key = path.to_str().ok_or("invalid workspace path")?;
        let db_path = database()?;
        let _guard = match guard(db_path.parent().unwrap(), (sid, key)) {
            Ok(g) => g,
            Err(e) => return Self::readonly(&path, sid, line, e),
        };
        let mut db = match writable(&db_path) {
            Ok(db) => db,
            Err(e) => return Self::readonly(&path, sid, line, e),
        };
        if line.trim() == "session clear" {
            let tx = db.transaction().map_err(db_error)?;
            tx.execute(
                "DELETE FROM sessions WHERE id=?1 AND root=?2",
                params![sid, key],
            )
            .map_err(db_error)?;
            tx.execute(
                "DELETE FROM edits WHERE id=?1 AND root=?2",
                params![sid, key],
            )
            .map_err(db_error)?;
            tx.execute(
                "DELETE FROM passive WHERE scope=?1",
                [fingerprint((sid, key))],
            )
            .map_err(db_error)?;
            tx.execute(
                "DELETE FROM opportunities WHERE scope=?1",
                [fingerprint((sid, key))],
            )
            .map_err(db_error)?;
            tx.commit().map_err(db_error)?;
            return Ok("session cleared".into());
        }
        let mut session = Self::open(&path)?;
        session.plugin = true;
        session.restore(&db, sid)?;
        let mut out = if let Some(request) = line.strip_prefix("display ") {
            session.display(request)?
        } else {
            session.line(line)?
        };
        if line.trim() == "stats" {
            let (reads, missed, tokens, blocked): (i64,i64,i64,i64) = db.query_row(
                "SELECT reads,missed,tokens,blocked FROM opportunities WHERE scope=?1 AND updated>=unixepoch()-86400",
                [fingerprint((sid,key))], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))
                .optional().map_err(db_error)?.unwrap_or_default();
            let optimized = session.usage.reads as i64;
            let total = reads + optimized;
            let adoption = (100 * optimized).checked_div(total).unwrap_or_default();
            out.push_str(&format!("Supported reads: {total} | optimized {optimized} | adoption {adoption}%\nMissed opportunities: {missed} (~{tokens} input tokens) | strict blocks {blocked}\n"));
            let (markers,typed,expanded):(i64,i64,i64)=db.query_row(
               "SELECT markers,typed,expanded FROM edits WHERE id=?1 AND root=?2 AND updated>=unixepoch()-86400",
               params![sid,key], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db_error)?.unwrap_or_default();
            let delta = expanded.saturating_add(3) / 4 - typed.saturating_add(3) / 4;
            let change = if delta < 0 {
                format!("~{} extra generation tokens", -delta)
            } else {
                format!("~{delta} generation tokens saved")
            };
            out.push_str(&format!(
                "Proposed edits: {markers} markers | {typed} -> {expanded} bytes | {change}\n"
            ));
        }
        let serialize = |s: &Session| {
            serde_json::to_vec(&(&s.memory, &s.active, &s.usage)).map_err(|e| e.to_string())
        };
        let mut saved = serialize(&session)?;
        if saved.len() > MAX_STATE {
            // Fingerprints are disposable. Do not evict real session vocabulary.
            session.usage.history = Default::default();
            saved = serialize(&session)?;
        }
        if saved.len() > MAX_STATE {
            if matches!(
                line.split_whitespace().next(),
                Some("session" | "capture" | "accept" | "bind" | "leave" | "use" | "suggest")
            ) {
                return Err("session exceeds 2 MiB, use @st session clear".into());
            }
            eprintln!("st: session full, request completed without updating statistics");
            return Ok(out);
        }
        let mut save = || -> Result<()> {
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_error)?;
            tx.execute_batch(
                "DELETE FROM sessions WHERE updated<unixepoch()-86400;
                             DELETE FROM edits WHERE updated<unixepoch()-86400;
                             DELETE FROM opportunities WHERE updated<unixepoch()-86400;
                             DELETE FROM passive WHERE updated<unixepoch()-86400;",
            )
            .map_err(db_error)?;
            if line.split_whitespace().eq(["suggest", "off"]) {
                tx.execute(
                    "DELETE FROM passive WHERE scope=?1",
                    [fingerprint((sid, key))],
                )
                .map_err(db_error)?;
            }
            if line.split_whitespace().eq(["stats", "reset"])
                || line.split_whitespace().eq(["suggest", "off"])
            {
                tx.execute(
                    "DELETE FROM opportunities WHERE scope=?1",
                    [fingerprint((sid, key))],
                )
                .map_err(db_error)?;
            }
            if line.split_whitespace().eq(["stats", "reset"]) {
                tx.execute(
                    "DELETE FROM edits WHERE id=?1 AND root=?2",
                    params![sid, key],
                )
                .map_err(db_error)?;
            }
            tx.execute(
                "INSERT OR REPLACE INTO sessions VALUES (?1,?2,unixepoch(),?3)",
                params![sid, key, saved],
            )
            .map_err(db_error)?;
            tx.commit().map_err(db_error)
        };
        if let Err(e) = save() {
            if matches!(
                line.split_whitespace().next(),
                Some(
                    "session"
                        | "use"
                        | "leave"
                        | "capture"
                        | "accept"
                        | "suggest"
                        | "stats"
                        | "bind"
                )
            ) {
                return Err(format!(
                    "session persistence failed: {e}. Check any dictionary writes before retrying"
                ));
            }
            eprintln!("st: request completed, statistics unavailable: {e}");
        }
        Ok(out)
    }
}
