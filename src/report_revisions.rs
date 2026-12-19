//! Report snapshots travel with the existing SQLite settings and backup.
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

const LIMIT: usize = 12;
const BYTES: usize = 24 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
pub struct Revision {
    pub date: String,
    pub body: String,
}

fn key(scope: &str, id: &str) -> String {
    format!("report.revisions.{scope}.{id}")
}

pub(crate) fn read(conn: &Connection, scope: &str, id: &str) -> Result<Vec<Revision>> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            [key(scope, id)],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default())
}

pub(crate) fn snapshot(conn: &Connection, scope: &str, id: &str, body: String) -> Result<()> {
    let mut versions = read(conn, scope, id)?;
    versions.insert(
        0,
        Revision {
            date: crate::domain::now(),
            body,
        },
    );
    let mut bytes = 0;
    versions.retain(|version| {
        bytes += version.body.len();
        bytes <= BYTES
    });
    versions.truncate(LIMIT);
    conn.execute(
        "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        rusqlite::params![key(scope, id), serde_json::to_string(&versions)?],
    )?;
    Ok(())
}
