//! Selection annotations are independent of the Markdown and live inside normal SQLite backups.
use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(super) struct Store {
    path: PathBuf,
    prefix: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Note {
    id: uuid::Uuid,
    version: String,
    block: u32,
    offset: u32,
    quote: String,
    before: String,
    after: String,
    memo: String,
    stock: String,
    thesis: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Change {
    Add { note: Note },
    Remove { id: uuid::Uuid },
}

pub(super) fn fingerprint(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

impl Store {
    pub(super) fn new(root: &Path, key: &str) -> Self {
        Self {
            path: root.join("atlas.sqlite3"),
            prefix: format!("reader-note:{}:", fingerprint(key)),
        }
    }

    fn connection(&self) -> Result<Connection> {
        let conn = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        conn.busy_timeout(std::time::Duration::from_secs(3))?;
        Ok(conn)
    }

    pub(super) fn list(&self) -> Result<Vec<Note>> {
        let conn = self.connection()?;
        let mut stmt =
            conn.prepare("SELECT value FROM settings WHERE key GLOB ? ORDER BY rowid")?;
        let rows = stmt.query_map([format!("{}*", self.prefix)], |row| row.get::<_, String>(0))?;
        rows.map(|json| Ok(serde_json::from_str(&json?)?)).collect()
    }

    pub(super) fn targets(&self) -> Result<Vec<(String, String, String)>> {
        let conn = self.connection()?;
        let mut stmt = conn.prepare("SELECT 'stock',id,name FROM stocks WHERE deleted=0 UNION ALL SELECT 'thesis',id,title FROM documents WHERE kind='thesis' AND deleted=0 ORDER BY 1,3")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn apply(&self, change: Change, version: &str) -> Result<()> {
        let mut conn = self.connection()?;
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        match change {
            Change::Add { note } => {
                ensure!(
                    note.version == version
                        && !note.quote.trim().is_empty()
                        && note.quote.len() <= 8_192
                        && note.memo.len() <= 8_192
                        && note.before.len() <= 512
                        && note.after.len() <= 512,
                    "인용 범위 또는 문서 버전을 확인하세요."
                );
                for (id, sql) in [(&note.stock, "SELECT EXISTS(SELECT 1 FROM stocks WHERE id=? AND deleted=0)"),
                    (&note.thesis, "SELECT EXISTS(SELECT 1 FROM documents WHERE id=? AND kind='thesis' AND deleted=0)")] {
                    ensure!(id.is_empty() || tx.query_row(sql, [id], |r| r.get::<_, bool>(0))?, "연결할 기록을 찾을 수 없습니다.");
                }
                let key = format!("{}{}", self.prefix, note.id);
                let json = serde_json::to_string(&note)?;
                let stored = tx.execute("INSERT OR IGNORE INTO settings(key,value) SELECT ?1,?2 WHERE (SELECT count(*) FROM settings WHERE key GLOB ?3)<512", params![key,json,format!("{}*",self.prefix)])?;
                ensure!(
                    stored == 1
                        || tx.query_row(
                            "SELECT EXISTS(SELECT 1 FROM settings WHERE key=? AND value=?)",
                            params![key, json],
                            |r| r.get::<_, bool>(0)
                        )?,
                    "문서당 메모 한도 또는 중복 메모를 확인하세요."
                );
            }
            Change::Remove { id } => {
                tx.execute(
                    "DELETE FROM settings WHERE key=?",
                    [format!("{}{id}", self.prefix)],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}
