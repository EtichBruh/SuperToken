//! Only the sandboxed CLI writes session state. The patch hook opens it read-only.
use crate::{Result, Session, Vocabulary, usage::Usage};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MAX_STATE: usize = 2 * 1024 * 1024;

fn database() -> Result<PathBuf> {
    let dir = match std::env::var_os("SUPERTOKEN_SESSION_DIR") {
        Some(dir) => PathBuf::from(dir),
        None if cfg!(windows) => std::env::temp_dir(),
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
    let mode = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NOFOLLOW)
        .map_err(db_error)?;
    db.busy_timeout(std::time::Duration::from_secs(3))
        .map_err(db_error)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA secure_delete=ON;")
        .map_err(db_error)?;
    Ok(db)
}

impl Session {
    pub fn valid_session(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 96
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
        }
        Ok(())
    }

    pub fn patch_session(root: &Path, sid: Option<&str>) -> Result<Self> {
        let mut session = Self::open(root)?;
        if let Some(id) = sid {
            if !Self::valid_session(id) {
                return Err("invalid Codex session id".into());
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

    /// Keep a read-modify-write atomic across parallel tool invocations.
    pub fn plugin_line(root: &Path, sid: &str, line: &str) -> Result<String> {
        if !Self::valid_session(sid) || line.len() > 8192 || line.contains('\0') {
            return Err("invalid plugin session or request".into());
        }
        let mut db = connect(&database()?, true)?;
        // Even a rejected first call must leave a usable database for the patch hook.
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS sessions(
            id TEXT, root TEXT, updated INTEGER, state BLOB, PRIMARY KEY(id,root));",
        )
        .map_err(db_error)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        tx.execute_batch("DELETE FROM sessions WHERE updated < unixepoch()-86400;")
            .map_err(db_error)?;
        let path = root.canonicalize().map_err(|e| e.to_string())?;
        let key = path.to_str().ok_or("invalid workspace path")?;
        if line.trim() == "session clear" {
            tx.execute(
                "DELETE FROM sessions WHERE id=?1 AND root=?2",
                params![sid, key],
            )
            .map_err(db_error)?;
            tx.commit().map_err(db_error)?;
            return Ok("session cleared".into());
        }
        let mut session = Self::open(&path)?;
        session.restore(&tx, sid)?;
        let out = if let Some(request) = line.strip_prefix("display ") {
            session.display(request)?
        } else {
            session.line(line)?
        };
        let saved = serde_json::to_vec(&(&session.memory, &session.active, &session.usage))
            .map_err(|e| e.to_string())?;
        if saved.len() > MAX_STATE {
            return Err("session exceeds 2 MiB, use @st session clear".into());
        }
        tx.execute(
            "INSERT OR REPLACE INTO sessions VALUES (?1,?2,unixepoch(),?3)",
            params![sid, key, saved],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(out)
    }
}
