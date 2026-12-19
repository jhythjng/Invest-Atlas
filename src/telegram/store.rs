use anyhow::{ensure, Result};
use chrono::NaiveDate;
use pulldown_cmark::{Event, Parser, Tag};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};

pub(super) const MAX_MARKDOWN: usize = 12 * 1024 * 1024;
pub(super) const PAGE_SIZE: usize = 60;

pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    let mut version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == 5 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "CREATE TABLE telegram_entries (
               id TEXT PRIMARY KEY, title TEXT NOT NULL, date TEXT NOT NULL,
               channel TEXT NOT NULL, markdown TEXT NOT NULL, updated TEXT NOT NULL,
               deleted INTEGER NOT NULL DEFAULT 0 CHECK(deleted IN (0,1))
             );
             CREATE INDEX telegram_list_date ON telegram_entries(deleted,date DESC,updated DESC,id);
             CREATE INDEX telegram_list_title ON telegram_entries(deleted,title COLLATE NOCASE);
             CREATE INDEX telegram_list_channel ON telegram_entries(deleted,channel COLLATE NOCASE);",
        )?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(6,?1)",
            [crate::domain::now()],
        )?;
        tx.pragma_update(None, "user_version", 6)?;
        tx.commit()?;
        version = 6;
    }
    if matches!(version, 6 | 7) {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE telegram_entries ADD COLUMN saved TEXT NOT NULL DEFAULT '';
             UPDATE telegram_entries SET saved=updated;
             CREATE INDEX telegram_report_saved ON telegram_entries(deleted,saved DESC);",
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO schema_migrations VALUES(8,?1)",
            [crate::domain::now()],
        )?;
        tx.pragma_update(None, "user_version", 8)?;
        tx.commit()?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Field {
    Title,
    #[default]
    Date,
    Channel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    pub field: Field,
    pub descending: bool,
}

impl Default for Order {
    fn default() -> Self {
        Self {
            field: Field::Date,
            descending: true,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub order: Order,
    pub last_author: String,
    pub prompt: Option<String>,
    pub query: String,
    pub author: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListKey {
    pub order: Order,
    pub offset: usize,
    pub query: String,
    pub author: Option<String>,
}

pub struct Listing {
    pub rows: Vec<Summary>,
    pub total: usize,
    pub authors: Vec<String>,
    pub latest: Option<Latest>,
}

pub struct Latest {
    pub id: String,
    pub title: String,
    pub date: String,
    pub author: String,
    pub sections: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub date: String,
    pub channel: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub date: String,
    pub channel: String,
    pub markdown: String,
}

impl Entry {
    pub(crate) fn new(markdown: String) -> Self {
        let mut entry = Self {
            id: crate::domain::id(),
            title: String::new(),
            date: String::new(),
            channel: String::new(),
            markdown,
        };
        entry.infer_metadata();
        entry
    }

    fn infer_metadata(&mut self) {
        let fields = metadata(&self.markdown);
        if self.title.trim().is_empty() {
            self.title = fields.title;
        }
        if self.channel.trim().is_empty() {
            self.channel = fields.channel;
        }
        if self.date.trim().is_empty() {
            self.date = fields.date;
        }
    }

    pub(super) fn validate(&mut self) -> Result<()> {
        ensure!(
            !self
                .markdown
                .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                .is_empty(),
            "Markdown 본문을 입력하세요."
        );
        ensure!(
            self.markdown.len() <= MAX_MARKDOWN,
            "한 문서에 Markdown을 12 MiB까지 저장할 수 있습니다."
        );
        self.title = self.title.trim().to_owned();
        self.channel = self.channel.trim().to_owned();
        self.date = self.date.trim().to_owned();
        if self.title.is_empty() {
            self.title = "제목 없는 분석 리포트".into();
        }
        ensure!(
            self.title.chars().count() <= 300 && self.channel.chars().count() <= 300,
            "제목과 작성자는 각 300자 이내로 입력하세요."
        );
        if !self.date.is_empty() {
            self.date = normalized_date(&self.date)
                .ok_or_else(|| anyhow::anyhow!("날짜를 YYYY-MM-DD 형식으로 입력하세요."))?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Metadata {
    pub title: String,
    pub date: String,
    analysis_date: String,
    pub channel: String,
    author: String,
    pub source: String,
}

fn fields(key: &str, value: &str, metadata: &mut Metadata) {
    let key = key
        .trim()
        .trim_matches(['*', '_', '`'])
        .to_ascii_lowercase();
    let value = value.trim().trim_matches(['*', '`']).trim();
    if value.is_empty() {
        return;
    }
    let field = match key.as_str() {
        "제목" | "title" => &mut metadata.title,
        "채널"
        | "채널명"
        | "채널 이름"
        | "출처 채널"
        | "텔레그램 채널"
        | "channel"
        | "channel_name"
        | "channel name" => &mut metadata.channel,
        "출처" | "자료 출처" | "원문 링크" | "source" | "source_url" | "source_name" => {
            &mut metadata.source
        }
        "작성자" | "보낸 사람" | "author" | "from" | "sender" => &mut metadata.author,
        "분석 기준일" | "분석기준일" | "기준일" | "analysis_date" | "as_of" => {
            if metadata.analysis_date.is_empty() {
                metadata.analysis_date = normalized_date(value).unwrap_or_default();
            }
            return;
        }
        "날짜" | "작성일" | "게시일" | "발행일" | "일자" | "작성 날짜" | "date" | "created_at"
        | "published_at" | "timestamp" => {
            if metadata.date.is_empty() {
                metadata.date = normalized_date(value).unwrap_or_default();
            }
            return;
        }
        _ => return,
    };
    if field.is_empty() {
        *field = value.chars().take(160).collect();
    }
}

fn normalized_date(value: &str) -> Option<String> {
    let value = value
        .trim()
        .trim_matches(['[', ']', '(', ')', '"', '\'', '*']);
    if let Some(iso) = value.get(..10).filter(|_| {
        value
            .get(10..)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with([' ', 'T', 't']))
    }) {
        for format in ["%Y-%m-%d", "%Y.%m.%d", "%Y/%m/%d"] {
            if let Ok(date) = NaiveDate::parse_from_str(iso, format) {
                if date.format(format).to_string() == iso {
                    return Some(date.format("%Y-%m-%d").to_string());
                }
            }
        }
    }
    let (year, rest) = value.split_once('년')?;
    let (month, rest) = rest.split_once('월')?;
    let (day, _) = rest.split_once('일')?;
    let date = NaiveDate::from_ymd_opt(
        year.trim().parse().ok()?,
        month.trim().parse().ok()?,
        day.trim().parse().ok()?,
    )?;
    Some(date.format("%Y-%m-%d").to_string())
}

fn fence(line: &str) -> Option<(u8, usize, &str)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let byte = *trimmed.as_bytes().first()?;
    if !matches!(byte, b'`' | b'~') {
        return None;
    }
    let length = trimmed.bytes().take_while(|&x| x == byte).count();
    (length >= 3).then(|| (byte, length, trimmed[length..].trim()))
}

fn unwrapped(markdown: &str) -> &str {
    let text = markdown.trim_start_matches('\u{feff}').trim();
    let Some((first, tail)) = text.split_once('\n') else {
        return text;
    };
    let Some((marker, length, language)) = fence(first) else {
        return text;
    };
    let explicit = language.eq_ignore_ascii_case("markdown") || language.eq_ignore_ascii_case("md");
    let Some((body, last)) = tail.rsplit_once('\n') else {
        return text;
    };
    if !(explicit
        || (language.is_empty()
            && body.lines().next().is_some_and(|line| {
                line.starts_with("# ") || line.starts_with("## ") || line.trim_end() == "---"
            })))
        || !matches!(fence(last), Some((m, n, "")) if m == marker && n >= length)
    {
        return text;
    }
    // Some AI outputs use triple backticks for both the wrapper and a nested named block.
    // Only remove the wrapper if every intervening fence belongs to a nested block.
    let mut inner = None;
    for line in body.lines() {
        if let Some((m, n, info)) = fence(line) {
            match inner {
                Some((opening, size)) if m == opening && n >= size && info.is_empty() => {
                    inner = None
                }
                Some(_) => {}
                None if m == marker && n >= length && info.is_empty() => return text,
                None => inner = Some((m, n)),
            }
        }
    }
    if inner.is_none() {
        body
    } else {
        text
    }
}

pub(super) fn body(markdown: &str) -> &str {
    frontmatter(unwrapped(markdown)).1
}

pub(super) fn today() -> String {
    (chrono::Utc::now() + chrono::TimeDelta::hours(9))
        .format("%Y-%m-%d")
        .to_string()
}

fn frontmatter(text: &str) -> (Option<Mapping>, &str) {
    let Some((first, after)) = text.split_once('\n') else {
        return (None, text);
    };
    if first.trim_end() == "---" {
        let mut offset = 0;
        for line in after.split_inclusive('\n').take(60) {
            if line.trim_end() == "---" {
                if let Ok(values) = serde_yaml_ng::from_str::<Mapping>(&after[..offset]) {
                    return (Some(values), &after[offset + line.len()..]);
                }
                break;
            }
            offset += line.len();
        }
    }
    (None, text)
}

fn metadata_line(line: &str) -> &str {
    line.trim()
        .trim_start_matches(['#', '-', '+', '>', ' '])
        .trim_start_matches("* ")
        .trim_end_matches('#')
        .trim()
}

pub(crate) fn metadata(markdown: &str) -> Metadata {
    let mut meta = Metadata::default();
    let text = markdown.trim_start_matches('\u{feff}').trim_start();
    let text = match text.split_once('\n') {
        Some((first, tail)) if matches!(fence(first), Some((_, _, "markdown" | "md" | ""))) => tail,
        _ => text,
    };
    // Metadata is read near the top of an exported note, including while the user is typing.
    let end = text
        .char_indices()
        .nth(4096)
        .map_or(text.len(), |(offset, _)| offset);
    let (values, text) = frontmatter(&text[..end]);
    if let Some(values) = values {
        for (key, value) in values {
            if let (Some(key), Value::String(value)) = (key.as_str(), value) {
                fields(key, &value, &mut meta);
            }
        }
    }
    let mut heading = "";
    let mut top = "";
    let mut fallback = "";
    for (event, range) in Parser::new(text).into_offset_iter().take(320) {
        let (level, lines) = match event {
            Event::Start(Tag::Heading { level, .. }) => (Some(level), 1),
            Event::Start(Tag::Paragraph) => (None, 32),
            Event::Start(Tag::Item) => (None, 1),
            _ => continue,
        };
        for line in text[range].lines().take(lines) {
            let value = metadata_line(line);
            if let Some((key, rest)) = value.split_once([':', '：']) {
                fields(key, rest.trim_start_matches('*'), &mut meta);
            }
            let date = normalized_date(value);
            if let Some(level) = level {
                if top.is_empty() && level == pulldown_cmark::HeadingLevel::H1 && date.is_none() {
                    top = value;
                }
                if meta.date.is_empty() {
                    meta.date = date.clone().unwrap_or_default();
                }
                if heading.is_empty() && date.is_none() {
                    heading = value;
                }
            }
            if fallback.is_empty()
                && !value.is_empty()
                && date.is_none()
                && !value.contains([':', '：'])
            {
                fallback = value;
            }
        }
    }
    if !top.is_empty() {
        meta.title = top.chars().take(160).collect();
    } else if meta.title.is_empty() {
        meta.title = if heading.is_empty() {
            fallback
        } else {
            heading
        }
        .chars()
        .take(140)
        .collect();
    }
    if meta.source.is_empty() {
        meta.source.clone_from(&meta.channel);
    }
    if !meta.author.is_empty() {
        meta.channel = std::mem::take(&mut meta.author);
    }
    if !meta.analysis_date.is_empty() {
        meta.date = std::mem::take(&mut meta.analysis_date);
    }
    meta
}

pub(super) fn presentation(body: &str) -> String {
    crate::document_viewer::presentation(body, false)
}

pub(crate) fn listing(conn: &Connection, key: &ListKey) -> Result<Listing> {
    let ListKey {
        order,
        offset,
        query,
        author,
    } = key;
    let column = match order.field {
        Field::Title => "title COLLATE NOCASE",
        Field::Date => "date",
        Field::Channel => "channel COLLATE NOCASE",
    };
    let missing = match order.field {
        Field::Title => "",
        Field::Date => "(date=''),",
        Field::Channel => "(channel=''),",
    };
    let direction = if order.descending { "DESC" } else { "ASC" };
    let filter = "deleted=0 AND (?1 IS NULL OR channel=?1)
         AND (?2='' OR instr(lower(title),lower(?2))>0
         OR instr(lower(channel),lower(?2))>0 OR instr(lower(markdown),lower(?2))>0)";
    let mut stmt = conn.prepare(&format!(
        "SELECT id,title,date,channel,substr(markdown,1,4096) FROM telegram_entries WHERE {filter}
         ORDER BY {missing} {column} {direction},date DESC,saved DESC,rowid DESC LIMIT ?3 OFFSET ?4"
    ))?;
    let rows = stmt
        .query_map(params![author, query, PAGE_SIZE + 1, offset], |row| {
            Ok(Summary {
                id: row.get(0)?,
                title: row.get(1)?,
                date: row.get(2)?,
                channel: row.get(3)?,
                source: metadata(&row.get::<_, String>(4)?).source,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let total = conn.query_row(
        &format!("SELECT count(*) FROM telegram_entries WHERE {filter}"),
        params![author, query],
        |row| row.get(0),
    )?;
    let authors = conn.prepare(
        "SELECT DISTINCT channel FROM telegram_entries WHERE deleted=0 ORDER BY channel COLLATE NOCASE",
    )?.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    let latest = conn
        .query_row(
            "SELECT id,title,date,channel,substr(markdown,1,65000) FROM telegram_entries
         WHERE deleted=0 ORDER BY (date=''),date DESC,saved DESC,rowid DESC LIMIT 1",
            [],
            |row| {
                let title: String = row.get(1)?;
                let source: String = row.get(4)?;
                Ok(Latest {
                    id: row.get(0)?,
                    sections: crate::document_viewer::excerpts(body(&source), &title),
                    title,
                    date: row.get(2)?,
                    author: row.get(3)?,
                })
            },
        )
        .optional()?;
    Ok(Listing {
        rows,
        total,
        authors,
        latest,
    })
}

pub(super) fn read(conn: &Connection, id: &str) -> Result<Entry> {
    Ok(conn.query_row(
        "SELECT id,title,date,channel,markdown FROM telegram_entries WHERE id=?1 AND deleted=0",
        [id],
        |row| {
            Ok(Entry {
                id: row.get(0)?,
                title: row.get(1)?,
                date: row.get(2)?,
                channel: row.get(3)?,
                markdown: row.get(4)?,
            })
        },
    )?)
}

pub(super) fn save(conn: &Connection, mut entry: Entry) -> Result<Entry> {
    entry.validate()?;
    if entry.date.is_empty() {
        entry.date = today();
    }
    let tx = conn.unchecked_transaction()?;
    let previous: Option<String> = tx
        .query_row(
            "SELECT markdown FROM telegram_entries WHERE id=?1 AND deleted=0",
            [&entry.id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(previous) = previous.filter(|body| *body != entry.markdown) {
        crate::report_revisions::snapshot(&tx, "telegram", &entry.id, previous)?;
    }
    let changed = tx.execute(
        "INSERT INTO telegram_entries(id,title,date,channel,markdown,updated,saved)
         VALUES(?1,?2,?3,?4,?5,?6,?6) ON CONFLICT(id) DO UPDATE SET title=excluded.title,
         date=excluded.date,channel=excluded.channel,markdown=excluded.markdown,updated=excluded.updated
         WHERE telegram_entries.deleted=0",
        params![entry.id, entry.title, entry.date, entry.channel, entry.markdown, crate::domain::now()],
    )?;
    ensure!(
        changed == 1,
        "삭제된 문서입니다. 삭제를 취소한 뒤 다시 수정하세요."
    );
    tx.commit()?;
    Ok(entry)
}

#[cfg(test)]
fn active_ids(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT id FROM telegram_entries WHERE deleted=0 ORDER BY id")?;
    let rows = stmt.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn set_deleted(conn: &mut Connection, ids: &[String], deleted: bool) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    {
        let mut stmt = tx.prepare("UPDATE telegram_entries SET deleted=?2 WHERE id=?1")?;
        for id in ids {
            stmt.execute(params![id, deleted])?;
        }
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Page,
        backup,
        database::{Database, SCHEMA_VERSION},
        deletion::Stored,
        domain::{Document, Kind},
    };
    use std::collections::HashSet;

    fn list(conn: &Connection, order: Order, offset: usize) -> Result<Vec<Summary>> {
        Ok(listing(
            conn,
            &ListKey {
                order,
                offset,
                ..Default::default()
            },
        )?
        .rows)
    }

    #[test]
    fn saved_edit_snapshots_markdown_without_changing_id() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let db = crate::database::Database::open(temp.path())?;
        let original = "# 분석\n\n첫 번째 리포트.";
        let mut entry = save(&db.conn, Entry::new(original.into()))?;
        entry.markdown = "# 분석\n\n새 리포트.".into();
        let edited = save(&db.conn, entry.clone())?;
        assert_eq!(edited.id, entry.id);
        assert_eq!(read(&db.conn, &edited.id)?.markdown, edited.markdown);
        let versions = crate::report_revisions::read(&db.conn, "telegram", &edited.id)?;
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].body, original);
        Ok(())
    }

    #[test]
    fn telegram_metadata_handles_export_headings_yaml_and_inline_fields() {
        let raw = "\u{feff}```markdown\r\n---\r\nchannel_name: 가온 시장\r\ndate: 2026-12-01T08:30:44\r\nauthor: 애널리스트\r\n---\r\n# 시장 브리핑\r\n\r\n## 첫 메시지\r\n\r\n원문\r\n```";
        let entry = Entry::new(raw.into());
        assert_eq!(entry.title, "시장 브리핑");
        assert_eq!(entry.date, "2026-12-01");
        assert_eq!(entry.channel, "애널리스트");
        assert_eq!(entry.markdown, raw);
        assert!(presentation(body(raw)).contains("## 첫 메시지"));
        assert!(!presentation(body(raw)).contains("channel_name:"));

        let body = "# 장마감\n\n**작성자:** 리서치 데스크\n작성일: 2026년 11월 30일\n채널명: 글로벌 시황\n\n- 종가를 비교합니다.";
        let entry = Entry::new(body.into());
        assert_eq!(entry.title, "장마감");
        assert_eq!(entry.channel, "리서치 데스크");
        assert_eq!(entry.date, "2026-11-30");

        let entry = Entry::new("# 에너지\n\n- 작성자: 에너지 브리핑\n- 날짜: 2026.12.01\n\n```\n채널명: 다른 채널\n```".into());
        assert_eq!(entry.channel, "에너지 브리핑");
        assert_eq!(entry.date, "2026-12-01");
        let entry = Entry::new("일반 텍스트도 저장할 수 있습니다.".into());
        assert_eq!(entry.title, entry.markdown);
        assert!(entry.date.is_empty() && entry.channel.is_empty());
    }

    #[test]
    fn telegram_preview_does_not_follow_exported_files_or_execute_html() {
        let text = "![사진](photos/photo.jpg)\n\n[로컬](file:///private/file)\n\n[채널](https://t.me/channel/4)\n\n<script>alert(1)</script>\n\n| 열 | 값 |\n| -- | -- |\n| A | 1 |";
        let visible = presentation(text);
        assert!(visible.contains("이미지"));
        assert!(visible.contains("[채널](https://t.me/channel/4)"));
        assert!(visible.contains("| A | 1 |"));
        for hidden in ["photos/photo.jpg", "file://", "<script>", "alert(1)"] {
            assert!(!visible.contains(hidden));
        }
    }

    #[test]
    fn telegram_schema_upgrade_sort_delete_all_and_restore_keep_legacy_data() -> Result<()> {
        assert!(!Page::menu().contains(&Page::Telegram));
        assert!(!Page::menu().contains(&Page::Collections));
        assert!(!Page::menu().contains(&Page::Documents(Kind::Note)));

        let dir = tempfile::tempdir()?;
        let root = dir.path().join("data");
        let mut db = Database::open(&root)?;
        let mut legacy = Document::new(Kind::Note);
        legacy.title = "기존 수집 노트".into();
        legacy.body = "그대로 보존되는 본문".into();
        db.save_document(&legacy, "legacy")?;
        db.conn.execute_batch(
            "DROP TABLE telegram_entries;
                               DELETE FROM schema_migrations WHERE version=6;
                               PRAGMA user_version=5;",
        )?;
        drop(db);

        let mut db = Database::open(&root)?;
        assert_eq!(
            db.conn
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?,
            SCHEMA_VERSION
        );
        assert!(root.join("before-telegram-upgrade.sqlite3").is_file());
        assert_eq!(db.document(&legacy.id)?.body, legacy.body);
        assert_eq!(db.versions(&legacy.id)?.len(), 1);

        let mut ids = vec![];
        for (title, date, channel) in [
            ("가. 가장 최근", "2026-12-01", "뉴스"),
            ("나. 해외 시황", "2026-11-26", "가온"),
            ("다. 회사 분석", "2026-11-20", ""),
        ] {
            let raw = format!("# {title}\r\n\r\n## 본문\r\n\r\n세부 내용  ");
            let mut entry = Entry::new(raw.clone());
            entry.date = date.into();
            entry.channel = channel.into();
            let entry = save(&db.conn, entry)?;
            assert_eq!(read(&db.conn, &entry.id)?.markdown, raw);
            ids.push(entry.id);
        }
        for (field, descending, expected) in [
            (Field::Title, true, [2, 1, 0]),
            (Field::Title, false, [0, 1, 2]),
            (Field::Date, true, [0, 1, 2]),
            (Field::Date, false, [2, 1, 0]),
            (Field::Channel, false, [1, 0, 2]),
            (Field::Channel, true, [0, 1, 2]),
        ] {
            let rows = list(&db.conn, Order { field, descending }, 0)?;
            assert_eq!(
                rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
                expected.map(|i| ids[i].as_str())
            );
        }

        // Whole-list deletion includes entries beyond the visible page.
        for i in 0..PAGE_SIZE {
            save(&db.conn, Entry::new(format!("# Note {i}")))?;
        }
        assert_eq!(list(&db.conn, Order::default(), 0)?.len(), PAGE_SIZE + 1);
        let destination = dir.path().join("backups");
        let snapshot = backup::create(&db, &destination, 4)?;
        let single = Stored::Telegram(vec![ids[0].clone()]);
        single.apply(&mut db, &destination, false, &HashSet::new())?;
        assert!(read(&db.conn, &ids[0]).is_err());
        assert_eq!(active_ids(&db.conn)?.len(), PAGE_SIZE + 2);
        single.apply(&mut db, &destination, true, &HashSet::new())?;
        let all = Stored::Telegram(active_ids(&db.conn)?);
        all.apply(&mut db, &destination, false, &HashSet::new())?;
        assert!(list(&db.conn, Order::default(), 0)?.is_empty());
        assert_eq!(db.document(&legacy.id)?.body, legacy.body);
        all.apply(&mut db, &destination, true, &HashSet::new())?;
        assert_eq!(active_ids(&db.conn)?.len(), PAGE_SIZE + 3);
        all.apply(&mut db, &destination, false, &HashSet::new())?;
        backup::restore(&mut db, &snapshot.path, &destination)?;
        drop(db);
        let db = Database::open(&root)?;
        assert_eq!(active_ids(&db.conn)?.len(), PAGE_SIZE + 3);
        assert_eq!(db.document(&legacy.id)?.body, legacy.body);
        db.integrity()?;
        Ok(())
    }
    #[test]
    fn telegram_list_searches_source_and_keeps_stable_saved_order() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let db = Database::open(folder.path())?;
        let input = "~~~markdown\r\n---\r\ntitle: YAML 제목\r\ndate: 2026-12-01\r\nauthor: Claude\r\nchannel_name: 공급망 브리핑\r\n---\r\n# 실제 제목\r\n\r\n- 분석 기준일: 2026-11-30\r\n\r\n## 시장\r\n\r\n한국어 및 HBM4\r\n\r\n```echarts\r\n{\"series\":[]}\r\n```\r\n~~~";
        let original = save(&db.conn, Entry::new(input.into()))?;
        assert_eq!(original.title, "실제 제목");
        assert_eq!(original.date, "2026-11-30");
        assert_eq!(original.channel, "Claude");
        assert_eq!(original.markdown, input);
        assert!(body(input).contains("```echarts"));
        let native = presentation(body(input));
        assert!(native.contains("차트 포함 보기"));
        assert!(native.contains("## 시장"));
        assert!(!native.contains("\"series\""));
        let mut later = save(
            &db.conn,
            Entry::new("# 지난 리포트\n\n분석 기준일: 2026-11-20\n\nKEYWORD".into()),
        )?;
        let find = listing(
            &db.conn,
            &ListKey {
                query: "hbm4".into(),
                author: Some("Claude".into()),
                ..Default::default()
            },
        )?;
        assert_eq!(find.rows.len(), 1);
        assert_eq!(find.rows[0].id, original.id);
        assert_eq!(find.rows[0].source, "공급망 브리핑");
        assert_eq!(find.authors, ["", "Claude"]);
        let mut edited = original.clone();
        edited.markdown.push('\n');
        edited.title = "수정 제목".into();
        save(&db.conn, edited)?;
        let all = listing(&db.conn, &ListKey::default())?;
        assert_eq!(all.total, 2);
        assert_eq!(all.rows[0].title, "수정 제목");
        later.date.clone_from(&original.date);
        let later = save(&db.conn, later)?;
        let tied = listing(&db.conn, &ListKey::default())?;
        assert_eq!(tied.rows[0].id, later.id);
        let mut later = later;
        later.date.clear();
        assert_eq!(save(&db.conn, later)?.date, today());
        Ok(())
    }

    #[test]
    fn upgrade_preserves_archived_posts_and_legacy_markdown_from_v7() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let db = Database::open(folder.path())?;
        assert!(super::super::legacy::read(&db.conn, "1")?.is_none());
        let entry = save(&db.conn, Entry::new("# 이전 리포트\n\n원문".into()))?;
        db.conn
            .execute_batch(include_str!("../../tests/fixtures/telegram-v7-schema.sql"))?;
        db.conn.execute_batch(
            "INSERT INTO tg_channels(key,telegram_id,name,kind,imported_at,created_at,updated_at)
             VALUES('channel:1',1,'보존 채널','public_channel',0,0,0);
             INSERT INTO tg_messages(channel,telegram_id,imported,original_text,text,formatting,raw,raw_hash)
             VALUES('channel:1',2,0,'저장 본문','저장 본문','[]','{}','hash');
             INSERT INTO tg_message_revisions VALUES (1,'prior','{}',0);
             DROP INDEX telegram_report_saved;
             ALTER TABLE telegram_entries DROP COLUMN saved;
             DELETE FROM schema_migrations WHERE version=8;
             INSERT INTO schema_migrations VALUES(7,'legacy');
             PRAGMA user_version=7;"
        )?;
        drop(db);
        let db = Database::open(folder.path())?;
        assert!(folder
            .path()
            .join("before-telegram-dashboard.sqlite3")
            .exists());
        assert_eq!(read(&db.conn, &entry.id)?.markdown, entry.markdown);
        let (saved, modified): (String, String) = db.conn.query_row(
            "SELECT saved,updated FROM telegram_entries WHERE id=?1",
            [&entry.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(saved, modified);
        let post = super::super::legacy::read(&db.conn, "1")?.unwrap();
        assert_eq!(post.text, "저장 본문");
        assert_eq!(
            db.conn
                .query_row("SELECT count(*) FROM tg_message_revisions", [], |r| r
                    .get::<_, i64>(0))?,
            1
        );
        db.integrity()?;
        Ok(())
    }
}
