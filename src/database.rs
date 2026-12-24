use crate::domain::*;
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: i64 = 9;

pub struct Database {
    pub conn: Connection,
    pub root: PathBuf,
}
impl Database {
    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root.join("attachments"))?;
        let mut conn = Connection::open(root.join("atlas.sqlite3"))?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;",
        )?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            bail!("이 데이터는 더 새로운 프로그램이 필요합니다 / Newer database schema")
        }
        if version == 0 {
            let tx = conn.transaction()?;
            tx.execute_batch(include_str!("schema.sql"))?;
            tx.commit()?;
        }
        if (1..SCHEMA_VERSION).contains(&version) {
            let path = root.join(match version {
                1 => "before-research-upgrade.sqlite3",
                4 => "before-library-separation.sqlite3",
                5 => "before-telegram-upgrade.sqlite3",
                6 | 7 => "before-telegram-dashboard.sqlite3",
                8 => "before-research-hub.sqlite3",
                _ => "before-intelligence-upgrade.sqlite3",
            });
            if !path.try_exists()? {
                let stage = tempfile::NamedTempFile::new_in(root)?;
                {
                    let mut dest = Connection::open(stage.path())?;
                    let copy = rusqlite::backup::Backup::new(&conn, &mut dest)?;
                    copy.run_to_completion(128, std::time::Duration::from_millis(5), None)?;
                    drop(copy);
                    validate_connection(&dest)?;
                }
                stage.persist_noclobber(path)?;
            }
        }
        Self::migrate(&mut conn)?;
        let db = Self {
            conn,
            root: root.to_path_buf(),
        };
        db.integrity()?;
        if let Err(error) = crate::library::rich_report::import_chart_views(&db.conn, root) {
            tracing::warn!("차트 설정 가져오기 실패: {error}");
        }
        if version == 0 {
            for (name,body) in [("기업 리뷰 · 핵심 질문","## 투자 논거\n- 기업의 경쟁우위는 무엇인가?\n- 시장과 내 예상의 차이는 무엇인가?\n\n## 변화와 반증\n- 마지막 리뷰 이후 달라진 사실은 무엇인가?\n- 기업가치가 변했는가, 주가만 변했는가?\n- 투자 논거가 틀렸음을 인정할 조건은?\n\n## 결정\n- 아무것도 하지 않는 대안과 비교했는가?"),("반도체 · AI 인프라","## 수요와 공급\n- DRAM 현물·계약 가격과 NAND 가격\n- HBM 가격, 공급 증가율과 수요\n- 비트 수요·공급 증가율, 생산능력 증설 시점\n- 고객 및 제조사 재고, 중복 주문 가능성\n- 장기 공급계약의 구속력\n\n## AI 인프라\n- GPU 판매·임대 가격, ASIC·TPU 수요\n- AI 칩당 메모리·MLCC 탑재량\n- 빅테크 설비투자와 데이터센터 전력 확보\n- AI 기업 매출·현금흐름·자금조달\n- 모델 효율화와 총수요 변화\n- 중국 반도체 생산능력과 기술력\n- 기술 세대 전환과 사이클 정점 신호"),("투자 일기 · 하루 정리","## 오늘의 시장\n\n## 새롭게 확인한 사실\n\n## 오늘의 판단\n\n## 감정과 거래 동기\n\n## 내일 확인할 질문"),("투자 판단 · 검증 기록","## 1. 거래 동기\n\n## 2. 객관적 변화\n\n## 3. 기존 가설 검증\n\n## 4. 미래 실적과 가치\n\n## 5. 가장 강력한 반론\n\n## 6. 포트폴리오 위험\n\n## 7. 감정 상태\n\n## 8. 냉각시간 및 예외 사유\n\n## 9. 최종 판단과 규모\n\n## 10. 사후 평가 예정일")]{db.save_template(&Template{deleted:false,id:id(),name:name.into(),body:body.into()})?;}
        }
        Ok(db)
    }
    pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
        crate::library::migrate(conn)?;
        crate::intelligence::store::migrate(conn)?;
        crate::letters::migrate(conn)?;
        crate::telegram::store::migrate(conn)?;
        crate::hub::store::migrate(conn)
    }
    pub fn integrity(&self) -> Result<()> {
        validate_connection(&self.conn)
    }
    pub fn stocks(&self) -> Result<Vec<Stock>> {
        let mut s = self
            .conn
            .prepare("SELECT json FROM stocks ORDER BY deleted,name COLLATE NOCASE LIMIT 10000")?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }
    pub fn save_stock(&self, s: &Stock) -> Result<()> {
        if s.name.trim().is_empty() {
            bail!("기업명을 입력하세요 / Company name required")
        }
        self.conn.execute("INSERT INTO stocks(id,name,ticker,deleted,json) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET name=excluded.name,ticker=excluded.ticker,deleted=excluded.deleted,json=excluded.json",params![s.id,s.name,s.ticker,s.deleted,serde_json::to_string(s)?])?;
        Ok(())
    }
    pub fn save_document(&mut self, d: &Document, reason: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        Self::write_document(&tx, d, reason)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn update_review_documents<T>(
        &mut self,
        updates: impl IntoIterator<Item = (String, String, T)>,
        mut edit: impl FnMut(&mut Document, T) -> Option<&'static str>,
    ) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for (id, expected_revision, update) in updates {
            let mut review = Self::read_document(&tx, &id)?;
            if review.kind != Kind::Review || review.deleted || review.updated != expected_revision
            {
                bail!("리뷰가 변경되었거나 삭제되었습니다. 표에서 대상 날짜를 다시 선택하세요.")
            }
            if let Some(reason) = edit(&mut review, update) {
                review.updated = now();
                Self::write_document(&tx, &review, reason)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn write_document(
        tx: &rusqlite::Transaction<'_>,
        d: &Document,
        reason: &str,
    ) -> Result<()> {
        validate_document(d)?;
        let json = serde_json::to_string(d)?;
        let previous: Option<String> = tx
            .query_row("SELECT json FROM documents WHERE id=?1", [&d.id], |r| {
                r.get(0)
            })
            .optional()?;
        if previous.as_deref() == Some(&json) {
            return Ok(());
        }
        tx.execute("INSERT INTO documents(id,kind,title,date,body,tags,updated,deleted,json) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(id) DO UPDATE SET title=excluded.title,date=excluded.date,body=excluded.body,tags=excluded.tags,updated=excluded.updated,deleted=excluded.deleted,json=excluded.json",params![d.id,d.kind.key(),d.title,d.date,d.markdown(),d.tags,d.updated,d.deleted,json])?;
        tx.execute("DELETE FROM entity_links WHERE document_id=?1", [&d.id])?;
        for stock in &d.stock_ids {
            tx.execute(
                "INSERT OR IGNORE INTO entity_links(document_id,stock_id) VALUES(?1,?2)",
                params![d.id, stock],
            )?;
        }
        tx.execute(
            "INSERT INTO document_versions(document_id,created,reason,json) VALUES(?1,?2,?3,?4)",
            params![d.id, now(), reason, json],
        )?;
        Ok(())
    }
    /// 글의 산업 · 테마를 바꾼다. 본문을 고친 것이 아니므로 수정 시각은 두어
    /// 목록에서 자리가 바뀌지 않는다.
    pub fn set_topics(&mut self, id: &str, topics: Vec<crate::domain::Topic>) -> Result<Document> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut document = Self::read_document(&tx, id)?;
        document.topics = topics;
        Self::write_document(&tx, &document, "산업 · 테마 지정")?;
        tx.commit()?;
        Ok(document)
    }

    /// 글에 붙은 이름 하나를 모두 바꾸거나(`new`) 뗀다. 휴지통의 글도 포함한다.
    /// 바뀐 글의 수를 돌려준다.
    pub fn replace_topic(
        &mut self,
        source: crate::domain::TopicSource,
        old: &str,
        new: Option<&str>,
    ) -> Result<usize> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let ids: Vec<String> = tx
            .prepare(
                "SELECT id FROM documents WHERE EXISTS(
                   SELECT 1 FROM json_each(documents.json,'$.topics') t
                   WHERE json_extract(t.value,'$.source')=?1)",
            )?
            .query_map([source.key()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let old = old.to_lowercase();
        let mut changed = 0;
        for id in ids {
            let mut document = Self::read_document(&tx, &id)?;
            let mut topics: Vec<crate::domain::Topic> = Vec::new();
            for mut topic in std::mem::take(&mut document.topics) {
                if topic.source == source && topic.name.to_lowercase() == old {
                    let Some(new) = new else { continue };
                    new.clone_into(&mut topic.name);
                }
                if !topics.contains(&topic) {
                    topics.push(topic);
                }
            }
            document.topics = topics;
            let total = tx.total_changes();
            Self::write_document(&tx, &document, "종목 분류 이름 변경")?;
            changed += usize::from(tx.total_changes() != total);
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn set_documents_deleted(&mut self, ids: &[String], deleted: bool) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for id in ids {
            let mut document = Self::read_document(&tx, id)?;
            if document.deleted != deleted {
                document.deleted = deleted;
                document.updated = now();
                Self::write_document(&tx, &document, if deleted { "삭제" } else { "삭제 취소" })?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn document(&self, id: &str) -> Result<Document> {
        Self::read_document(&self.conn, id)
    }

    fn read_document(conn: &Connection, id: &str) -> Result<Document> {
        let json: String =
            conn.query_row("SELECT json FROM documents WHERE id=?1", [id], |row| {
                row.get(0)
            })?;
        Ok(serde_json::from_str(&json)?)
    }
    pub fn list(
        &self,
        kind: Option<Kind>,
        stock: Option<&str>,
        query: &str,
        trash: bool,
        offset: usize,
    ) -> Result<Vec<Summary>> {
        self.list_period(kind, stock, query, trash, offset, 0)
    }
    pub fn list_period(
        &self,
        kind: Option<Kind>,
        stock: Option<&str>,
        query: &str,
        trash: bool,
        offset: usize,
        days: u16,
    ) -> Result<Vec<Summary>> {
        self.list_view(
            &crate::app::Filter {
                kind,
                stock: stock.map(str::to_owned),
                query: query.into(),
                trash,
                offset,
                days,
                ..Default::default()
            },
            None,
        )
    }
    pub(crate) fn capture_theses(
        &self,
        query: &str,
        offset: usize,
        linked: Option<&str>,
    ) -> Result<(Vec<Summary>, Option<String>)> {
        let filter = crate::app::Filter {
            kind: Some(Kind::Thesis),
            query: query.into(),
            offset,
            ..Default::default()
        };
        let hits = self.list_view(&filter, Some(false))?;
        let title = match linked {
            Some(id) => self
                .conn
                .query_row(
                    "SELECT title FROM documents WHERE id=?1 AND kind='thesis' AND deleted=0",
                    [id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .map(|title| {
                    if title.trim().is_empty() {
                        "제목 없는 가설".into()
                    } else {
                        title
                    }
                }),
            None => None,
        };
        Ok((hits, title))
    }

    pub fn list_view(
        &self,
        f: &crate::app::Filter,
        archived: Option<bool>,
    ) -> Result<Vec<Summary>> {
        let (kind, stock, query, trash, offset, days) = (
            f.kind,
            f.stock.as_deref(),
            f.query.as_str(),
            f.trash,
            f.offset,
            f.days,
        );
        // instr is literal: Korean substrings, %, _, and punctuation are not SQL wildcards.
        // FTS5 complements this path for full-word searches; bounded result pages never load bodies.
        // A list of one kind and a timeline read by the date their rows show,
        // newest first; a mixed list and the trash put the last change first.
        let mut s = self.conn.prepare(
            "SELECT id,kind,title,date,updated,deleted,
                    CASE WHEN ?4='' THEN substr(json_extract(json,'$.body'),1,96)
                         ELSE substr(json_extract(json,'$.body'),
                           max(1,instr(lower(json_extract(json,'$.body')),lower(?4))-28),140)
                    END,tags,
                    coalesce((SELECT group_concat(s.name,' · ') FROM entity_links l
                              JOIN stocks s ON s.id=l.stock_id WHERE l.document_id=documents.id),''),
                    json_type(json,'$.indicator')='object',
                    CASE WHEN kind='decision' THEN json_extract(json,'$.decision_process') END,
                    CASE WHEN kind='thesis' THEN json_extract(json,'$.status') END,
                    kind='event' AND coalesce(json_extract(json,'$.traded'),0),
                    json_extract(json,'$.topics')
             FROM documents
             WHERE deleted=?1 AND (?2 IS NULL OR kind=?2)
               AND (?3 IS NULL OR id IN (SELECT document_id FROM entity_links WHERE stock_id=?3))
               AND (?4='' OR instr(lower(title||' '||body||' '||tags||' '||date),lower(?4))>0
                          OR rowid IN (SELECT rowid FROM search_index WHERE search_index MATCH ?5)
                          OR EXISTS(SELECT 1 FROM json_each(documents.json,'$.topics') t
                                    WHERE instr(lower(json_extract(t.value,'$.name')),lower(?4))>0))
               AND (?7=0 OR date>=date('now','localtime','-'||?7||' days'))
               AND (?8 IS NULL OR coalesce(json_extract(json,'$.archived'),0)=?8)
               AND (?10=0 OR json_extract(json,'$.capture.classified')=0)
               AND (?12 IS NULL OR CASE WHEN ?12=''
                      THEN coalesce(json_array_length(documents.json,'$.topics'),0)=0
                      ELSE EXISTS(SELECT 1 FROM json_each(documents.json,'$.topics') t
                                  WHERE json_extract(t.value,'$.source')=?12
                                    AND json_extract(t.value,'$.name')=?13) END)
               AND (?11 IS NULL OR coalesce(json_extract(json,'$.decision_process.action'),'')=?11)
             ORDER BY CASE WHEN ?9 OR (?2 IS NOT NULL AND ?1=0) THEN date END DESC,updated DESC,id DESC LIMIT 60 OFFSET ?6",
        )?;
        let fts = format!("\"{}\"", query.replace('"', "\"\""));
        let rows = s.query_map(
            params![
                trash,
                kind.map(|k| k.key()),
                stock,
                query,
                fts,
                offset as i64,
                days,
                archived,
                f.chronological,
                f.unclassified_only && !f.trash,
                (kind == Some(Kind::Decision))
                    .then_some(f.decision.query_key())
                    .flatten(),
                f.topic.as_ref().map(|pick| pick.key()),
                f.topic.as_ref().map(|pick| pick.name()),
            ],
            |r| {
                let key: String = r.get(1)?;
                Ok(Summary {
                    decision: r
                        .get::<_, Option<String>>(10)?
                        .and_then(|raw| serde_json::from_str(&raw).ok())
                        .map(|process| DecisionSummary::from_process(&process)),
                    excerpt: r.get(6)?,
                    tags: r.get(7)?,
                    topics: r
                        .get::<_, Option<String>>(13)?
                        .and_then(|raw| serde_json::from_str(&raw).ok())
                        .unwrap_or_default(),
                    stock_names: r.get(8)?,
                    has_indicator: r.get::<_, Option<bool>>(9)?.unwrap_or(false),
                    state: r.get::<_, Option<String>>(11)?.unwrap_or_default(),
                    done: r.get::<_, Option<bool>>(12)?.unwrap_or(false),
                    id: r.get(0)?,
                    kind: Kind::ALL
                        .into_iter()
                        .find(|k| k.key() == key)
                        .unwrap_or(Kind::Note),
                    title: r.get(2)?,
                    date: r.get(3)?,
                    updated: r.get(4)?,
                    deleted: r.get(5)?,
                })
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn counts(&self) -> Result<[i64; 4]> {
        Ok([
            self.conn
                .query_row("SELECT count(*) FROM stocks WHERE deleted=0", [], |r| {
                    r.get(0)
                })?,
            self.conn.query_row(
                "SELECT count(*) FROM documents WHERE kind='journal' AND deleted=0",
                [],
                |r| r.get(0),
            )?,
            self.conn.query_row(
                "SELECT count(*) FROM documents WHERE kind='review' AND deleted=0",
                [],
                |r| r.get(0),
            )?,
            self.conn.query_row(
                "SELECT count(*) FROM documents WHERE kind='thesis' AND deleted=0",
                [],
                |r| r.get(0),
            )?,
        ])
    }
    pub fn versions(&self, id: &str) -> Result<Vec<Version>> {
        let mut s=self.conn.prepare("SELECT id,created,reason,json FROM document_versions WHERE document_id=?1 ORDER BY id DESC LIMIT 100")?;
        let rows = s.query_map([id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        rows.map(|r| {
            let (id, created, reason, json) = r?;
            Ok(Version {
                id,
                created,
                reason,
                document: serde_json::from_str(&json)?,
            })
        })
        .collect()
    }
    pub fn templates(&self) -> Result<Vec<Template>> {
        Ok(self
            .all_templates()?
            .into_iter()
            .filter(|t| !t.deleted)
            .collect())
    }
    pub(crate) fn all_templates(&self) -> Result<Vec<Template>> {
        let mut s = self
            .conn
            .prepare("SELECT json FROM question_templates ORDER BY name")?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }
    pub fn save_template(&self, t: &Template) -> Result<()> {
        self.conn.execute("INSERT INTO question_templates(id,name,json) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET name=excluded.name,json=excluded.json",params![t.id,t.name,serde_json::to_string(t)?])?;
        Ok(())
    }
    pub fn delete_template(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM question_templates WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,value])?;
        Ok(())
    }
    pub fn attachments(&self, doc: &str) -> Result<Vec<Attachment>> {
        let mut s = self
            .conn
            .prepare("SELECT json FROM attachments WHERE document_id=?1")?;
        let rows = s.query_map([doc], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }
    pub fn attach(&self, doc: &str, path: &Path) -> Result<Attachment> {
        self.document(doc)?;
        Self::copy_attachment(&self.conn, &self.root, doc, path)
    }

    pub(crate) fn attach_with_draft(
        &mut self,
        doc: &str,
        path: &Path,
        draft: Option<&Document>,
    ) -> Result<Attachment> {
        let Some(draft) = draft.filter(|draft| draft.id == doc) else {
            return self.attach(doc, path);
        };
        let tx = self.conn.transaction()?;
        let exists = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1)",
            [doc],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            Self::write_document(&tx, draft, "일기 첨부로 최초 저장")?;
        }
        let attachment = Self::copy_attachment(&tx, &self.root, doc, path)?;
        if let Err(error) = tx.commit() {
            let _ =
                std::fs::remove_file(self.root.join("attachments").join(&attachment.stored_name));
            return Err(error.into());
        }
        Ok(attachment)
    }

    fn copy_attachment(
        conn: &Connection,
        root: &Path,
        doc: &str,
        path: &Path,
    ) -> Result<Attachment> {
        let meta = path.metadata()?;
        if !meta.is_file() {
            bail!("파일을 선택하세요")
        }
        let a = Attachment {
            deleted: false,
            id: id(),
            document_id: doc.into(),
            name: path
                .file_name()
                .context("파일명 없음")?
                .to_string_lossy()
                .into(),
            stored_name: id(),
            bytes: meta.len(),
        };
        let target = root.join("attachments").join(&a.stored_name);
        if let Err(e) = std::fs::copy(path, &target) {
            let _ = std::fs::remove_file(target);
            return Err(e.into());
        }
        if let Err(e) = conn.execute(
            "INSERT INTO attachments(id,document_id,json) VALUES(?1,?2,?3)",
            params![a.id, a.document_id, serde_json::to_string(&a)?],
        ) {
            let _ = std::fs::remove_file(target);
            return Err(e.into());
        }
        Ok(a)
    }
    pub fn export(&self) -> Result<Export> {
        fn json_rows<T: serde::de::DeserializeOwned>(c: &Connection, sql: &str) -> Result<Vec<T>> {
            let mut s = c.prepare(sql)?;
            let rows = s.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
        }
        let mut s = self
            .conn
            .prepare("SELECT id,created,reason,json FROM document_versions ORDER BY id")?;
        let versions = s
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .map(|r| {
                let (id, created, reason, j) = r?;
                Ok(Version {
                    id,
                    created,
                    reason,
                    document: serde_json::from_str(&j)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Export {
            format_version: 1,
            stocks: self.stocks()?,
            documents: json_rows(&self.conn, "SELECT json FROM documents ORDER BY updated")?,
            versions,
            templates: self.all_templates()?,
            attachments: json_rows(&self.conn, "SELECT json FROM attachments")?,
        })
    }
    pub fn import(&mut self, data: Export) -> Result<usize> {
        if data.format_version != 1 {
            bail!("지원하지 않는 JSON 버전")
        }
        // Merge only new IDs. Existing records and snapshots can never be overwritten by an import.
        self.conn.execute_batch("SAVEPOINT import_data")?;
        let result = (|| -> Result<usize> {
            let mut n = 0;
            for s in &data.stocks {
                let exists: bool = self.conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM stocks WHERE id=?1)",
                    [&s.id],
                    |r| r.get(0),
                )?;
                if !exists {
                    self.save_stock(s)?;
                }
            }
            for d in &data.documents {
                validate_document(d)?;
                let exists: bool = self.conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1)",
                    [&d.id],
                    |r| r.get(0),
                )?;
                if exists {
                    continue;
                }
                self.conn.execute("INSERT INTO documents(id,kind,title,date,body,tags,updated,deleted,json) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",params![d.id,d.kind.key(),d.title,d.date,d.markdown(),d.tags,d.updated,d.deleted,serde_json::to_string(d)?])?;
                for stock in &d.stock_ids {
                    self.conn.execute(
                        "INSERT OR IGNORE INTO entity_links(document_id,stock_id) VALUES(?1,?2)",
                        params![d.id, stock],
                    )?;
                }
                for v in data.versions.iter().filter(|v| v.document.id == d.id) {
                    self.conn.execute("INSERT INTO document_versions(document_id,created,reason,json) VALUES(?1,?2,?3,?4)",params![d.id,v.created,v.reason,serde_json::to_string(&v.document)?])?;
                }
                n += 1;
            }
            for t in data.templates {
                let exists: bool = self.conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM question_templates WHERE id=?1)",
                    [&t.id],
                    |r| r.get(0),
                )?;
                if !exists {
                    self.save_template(&t)?;
                }
            }
            Ok(n)
        })();
        match result {
            Ok(n) => {
                self.conn.execute_batch("RELEASE import_data")?;
                Ok(n)
            }
            Err(e) => {
                self.conn
                    .execute_batch("ROLLBACK TO import_data; RELEASE import_data")?;
                Err(e)
            }
        }
    }
}
pub fn validate_document(d: &Document) -> Result<()> {
    validate_id(&d.id)?;
    chrono::NaiveDate::parse_from_str(&d.date, "%Y-%m-%d")
        .context("날짜 형식은 YYYY-MM-DD입니다")?;
    for v in [d.fear, d.greed, d.buy_impulse, d.sell_impulse, d.confidence] {
        if !v.is_finite() || !(0.0..=100.).contains(&v) {
            bail!("감정/확신도는 0~100입니다")
        }
    }
    if d.portfolio_weight_pct
        .is_some_and(|v| !(0.0..=100.).contains(&v))
    {
        bail!("포트폴리오 비중은 0~100%입니다")
    }
    if d.market_cap.is_some_and(|v| v < 0.) || d.fair_cap.is_some_and(|v| v < 0.) {
        bail!("시가총액은 0 이상이어야 합니다")
    }
    for v in [
        d.price,
        d.fair_value,
        d.fair_cap,
        d.expected_profit,
        d.reported_profit,
        d.market_cap,
        d.expected_return_pct,
        d.portfolio_weight_pct,
    ]
    .into_iter()
    .flatten()
    {
        if !v.is_finite() {
            bail!("유한한 숫자가 필요합니다")
        }
    }
    crate::analytics::score(&d.sections)?;
    Ok(())
}
pub fn validate_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 100 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        bail!("유효하지 않은 기록 ID")
    };
    Ok(())
}
pub fn validate_connection(c: &Connection) -> Result<()> {
    let result: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if result != "ok" {
        bail!("데이터 무결성 오류: {result}")
    }
    if c.prepare("PRAGMA foreign_key_check")?
        .query([])?
        .next()?
        .is_some()
    {
        bail!("참조 무결성 오류")
    }
    Ok(())
}

#[cfg(test)]
mod capture_thesis_tests {
    use super::*;

    #[test]
    fn thesis_search_is_global_and_keeps_existing_archived_link() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut db = Database::open(folder.path())?;
        let mut active = Document::new(Kind::Thesis);
        active.title = "시장 점검".into();
        active.tags = "재고 신호".into();
        db.save_document(&active, "초기")?;
        let mut archived = Document::new(Kind::Thesis);
        archived.title = "이전 가설".into();
        archived.archived = true;
        db.save_document(&archived, "보관")?;
        let mut note = Document::new(Kind::Note);
        note.title = active.tags.clone();
        db.save_document(&note, "자료")?;

        let (hits, linked) = db.capture_theses("재고 신호", 0, Some(&archived.id))?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, active.id);
        assert_eq!(linked.as_deref(), Some("이전 가설"));
        assert!(db.capture_theses("재고 신호", 60, None)?.0.is_empty());
        assert_eq!(db.capture_theses("", 0, Some(&note.id))?.1, None);
        assert_eq!(db.capture_theses("", 0, None)?.0.len(), 1);
        Ok(())
    }
}

#[cfg(test)]
mod draft_attachment_tests {
    use super::*;

    #[test]
    fn a_list_of_one_kind_reads_by_the_entry_date_its_rows_show() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        for kind in [Kind::Journal, Kind::Thesis] {
            // The March entry was written first; the January one was edited
            // later.
            for (title, date, updated) in [
                ("3월", "2026-03-01", "2026-03-01T09:00:00+09:00"),
                ("1월", "2026-01-05", "2026-04-01T09:00:00+09:00"),
            ] {
                let mut d = Document::new(kind);
                d.title = title.into();
                d.date = date.into();
                d.updated = updated.into();
                db.save_document(&d, "테스트")?;
            }
        }
        let titles = |kind| -> Result<Vec<String>> {
            let filter = crate::app::Filter {
                kind: Some(kind),
                ..Default::default()
            };
            Ok(db
                .list_view(&filter, Some(false))?
                .into_iter()
                .map(|row| row.title)
                .collect())
        };
        assert_eq!(titles(Kind::Journal)?, ["3월", "1월"]);
        assert_eq!(titles(Kind::Thesis)?, ["3월", "1월"]);
        // A mixed list keeps the last change first.
        let mixed = db.list_view(&crate::app::Filter::default(), Some(false))?;
        assert_eq!(mixed[0].title, "1월");
        Ok(())
    }

    #[test]
    fn the_calendar_marks_days_with_live_events_only() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        for (date, archived, deleted) in [
            ("2026-12-03", false, false),
            ("2026-12-03", false, false),
            ("2026-12-09", true, false),
            ("2026-12-15", false, true),
        ] {
            let mut event = Document::new(Kind::Event);
            event.date = date.into();
            event.archived = archived;
            event.deleted = deleted;
            db.save_document(&event, "테스트")?;
        }
        let mut journal = Document::new(Kind::Journal);
        journal.date = "2026-12-20".into();
        db.save_document(&journal, "테스트")?;
        let days = crate::workspace::Feed::event_days(&db)?;
        assert_eq!(days.into_iter().collect::<Vec<_>>(), ["2026-12-03"]);
        Ok(())
    }

    #[test]
    fn list_rows_carry_a_thesis_status_and_a_done_event() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let mut thesis = Document::new(Kind::Thesis);
        thesis.status = "약화됨".into();
        let mut event = Document::new(Kind::Event);
        event.traded = true;
        let mut journal = Document::new(Kind::Journal);
        journal.status = "관망".into();
        journal.traded = true;
        for d in [&thesis, &event, &journal] {
            db.save_document(d, "테스트")?;
        }
        let rows = db.list_view(&crate::app::Filter::default(), Some(false))?;
        let row = |id: &str| rows.iter().find(|row| row.id == id).cloned();
        let (thesis, event, journal) = (row(&thesis.id), row(&event.id), row(&journal.id));
        assert_eq!(
            thesis.map(|r| (r.state, r.done)),
            Some(("약화됨".into(), false))
        );
        assert_eq!(
            event.map(|r| (r.state, r.done)),
            Some((String::new(), true))
        );
        // A journal's decision and trade flag are not a status.
        assert_eq!(
            journal.map(|r| (r.state, r.done)),
            Some((String::new(), false))
        );
        Ok(())
    }

    #[test]
    fn attachment_promotes_an_empty_journal_only_after_the_file_is_saved() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let mut draft = Document::new(Kind::Journal);
        let file = root.path().join("첨부.txt");
        assert!(db
            .attach_with_draft(&draft.id, &file, Some(&draft))
            .is_err());
        assert!(db.document(&draft.id).is_err());
        std::fs::write(&file, "첨부 내용")?;
        let attachment = db.attach_with_draft(&draft.id, &file, Some(&draft))?;
        assert_eq!(db.document(&draft.id)?.kind, Kind::Journal);
        assert_eq!(db.attachments(&draft.id)?.len(), 1);
        assert_eq!(
            std::fs::read_to_string(root.path().join("attachments").join(attachment.stored_name))?,
            "첨부 내용",
        );
        let original = draft.clone();
        draft.body = "새 본문".into();
        db.save_document(&draft, "편집")?;
        db.attach_with_draft(&draft.id, &file, Some(&original))?;
        assert_eq!(db.document(&draft.id)?.body, "새 본문");
        assert_eq!(db.export()?.documents.len(), 1);
        Ok(())
    }
}
