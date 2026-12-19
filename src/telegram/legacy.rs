// Saved reports and follow-up notes may still link to a message imported in 0.19.0.
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension};

pub(crate) struct Message {
    pub channel: String,
    pub text: String,
    pub source: Option<String>,
}

pub(crate) fn read(conn: &Connection, id: &str) -> Result<Option<Message>> {
    let present: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='tg_messages' AND type='table')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT coalesce(c.name,''),m.original_text,m.source_url
         FROM tg_messages m JOIN tg_channels c ON c.key=m.channel
         WHERE m.id=?1 AND m.deleted=0",
            [id],
            |row| {
                Ok(Message {
                    channel: row.get(0)?,
                    text: row.get(1)?,
                    source: row.get(2)?,
                })
            },
        )
        .optional()?)
}
