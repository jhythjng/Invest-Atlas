//! 자료 한 건의 검증 상태 · 성격 · 관점 · 메모와 그 이력. 자동으로 정하지 않는다.

use super::items::{Item, ItemKind};
use crate::{app::Atlas, theme};
use anyhow::{ensure, Result};
use eframe::egui::{self, RichText};
use rusqlite::{params, Connection, OptionalExtension};

pub const VERIFICATIONS: [(&str, &str); 5] = [
    ("unverified", "미검증"),
    ("checking", "확인 중"),
    ("confirmed", "확인됨"),
    ("partly", "일부 확인"),
    ("refuted", "반박됨"),
];
pub const NATURES: [(&str, &str); 4] = [
    ("unset", "구분 없음"),
    ("fact", "사실"),
    ("estimate", "추정"),
    ("opinion", "의견"),
];
pub const STANCES: [(&str, &str); 4] = [
    ("unset", "관점 없음"),
    ("bull", "긍정"),
    ("bear", "부정"),
    ("neutral", "중립"),
];
/// 출처별 판정 건수가 이보다 적으면 "표본이 적음"으로 표시한다.
pub const SMALL_SAMPLE: usize = 5;

pub fn label(list: &[(&'static str, &'static str)], key: &str) -> &'static str {
    list.iter()
        .find(|(k, _)| *k == key)
        .map_or(list[0].1, |(_, l)| l)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemState {
    pub verification: String,
    pub nature: String,
    pub stance: String,
    pub note: String,
    pub updated: String,
}

impl Default for ItemState {
    fn default() -> Self {
        Self {
            verification: "unverified".into(),
            nature: "unset".into(),
            stance: "unset".into(),
            note: String::new(),
            updated: String::new(),
        }
    }
}

pub fn get(conn: &Connection, kind: ItemKind, id: &str) -> Result<ItemState> {
    Ok(conn
        .query_row(
            "SELECT verification,nature,stance,note,updated FROM hub_item_state WHERE item_kind=?1 AND item_id=?2",
            params![kind.key(), id],
            |r| {
                Ok(ItemState {
                    verification: r.get(0)?,
                    nature: r.get(1)?,
                    stance: r.get(2)?,
                    note: r.get(3)?,
                    updated: r.get(4)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

/// 상태를 저장하고 바뀐 항목마다 이력을 남긴다. 바뀐 것이 없으면 거짓.
pub fn set(conn: &mut Connection, kind: ItemKind, id: &str, next: &ItemState) -> Result<bool> {
    ensure!(
        VERIFICATIONS.iter().any(|(k, _)| *k == next.verification)
            && NATURES.iter().any(|(k, _)| *k == next.nature)
            && STANCES.iter().any(|(k, _)| *k == next.stance),
        "알 수 없는 상태 값입니다."
    );
    ensure!(
        next.note.chars().count() <= 4000,
        "메모는 4,000자 이내로 적으세요."
    );
    let tx = conn.transaction()?;
    let before = get(&tx, kind, id)?;
    let stamp = crate::domain::now();
    let mut changed = false;
    for (field, old, new) in [
        ("verification", &before.verification, &next.verification),
        ("nature", &before.nature, &next.nature),
        ("stance", &before.stance, &next.stance),
        ("note", &before.note, &next.note),
    ] {
        if old != new {
            changed = true;
            tx.execute(
                "INSERT INTO hub_state_history(item_kind,item_id,field,before,after,at) VALUES(?1,?2,?3,?4,?5,?6)",
                params![kind.key(), id, field, old, new, stamp],
            )?;
        }
    }
    if changed {
        tx.execute(
            "INSERT INTO hub_item_state(item_kind,item_id,verification,nature,stance,note,updated)
             VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(item_kind,item_id) DO UPDATE SET verification=excluded.verification,
               nature=excluded.nature,stance=excluded.stance,note=excluded.note,updated=excluded.updated",
            params![
                kind.key(),
                id,
                next.verification,
                next.nature,
                next.stance,
                next.note,
                stamp
            ],
        )?;
    }
    tx.commit()?;
    Ok(changed)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub field: String,
    pub before: String,
    pub after: String,
    pub at: String,
}

pub fn history(conn: &Connection, kind: ItemKind, id: &str) -> Result<Vec<Change>> {
    let mut stmt = conn.prepare(
        "SELECT field,before,after,at FROM hub_state_history WHERE item_kind=?1 AND item_id=?2 ORDER BY id DESC LIMIT 50",
    )?;
    let rows = stmt
        .query_map(params![kind.key(), id], |r| {
            Ok(Change {
                field: r.get(0)?,
                before: r.get(1)?,
                after: r.get(2)?,
                at: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn field_label(field: &str, value: &str) -> String {
    match field {
        "verification" => label(&VERIFICATIONS, value).into(),
        "nature" => label(&NATURES, value).into(),
        "stance" => label(&STANCES, value).into(),
        _ if value.is_empty() => "(비어 있음)".into(),
        _ => value.chars().take(40).collect(),
    }
}

/// 출처 하나의 판정 집계. 점수로 합치지 않는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceRecord {
    pub kind: String,
    pub handle: String,
    pub total: usize,
    pub confirmed: usize,
    pub partly: usize,
    pub refuted: usize,
    pub checking: usize,
}

impl SourceRecord {
    pub fn judged(&self) -> usize {
        self.confirmed + self.partly + self.refuted
    }
    pub fn small(&self) -> bool {
        self.judged() < SMALL_SAMPLE
    }
}

pub fn source_records(conn: &Connection) -> Result<Vec<SourceRecord>> {
    let mut stmt = conn.prepare(
        "SELECT s.kind,s.handle,count(*),
           sum(coalesce(st.verification,'')='confirmed'),sum(coalesce(st.verification,'')='partly'),
           sum(coalesce(st.verification,'')='refuted'),sum(coalesce(st.verification,'')='checking')
         FROM hub_source s JOIN hub_item_origin o ON o.source=s.id
         LEFT JOIN hub_item_state st ON st.item_kind=o.item_kind AND st.item_id=o.item_id
         GROUP BY s.id ORDER BY count(*) DESC,s.handle COLLATE NOCASE LIMIT 500",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(SourceRecord {
                kind: r.get(0)?,
                handle: r.get(1)?,
                total: r.get(2)?,
                confirmed: r.get(3)?,
                partly: r.get(4)?,
                refuted: r.get(5)?,
                checking: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// 연구 데스크 "검증 필요" 카드: 확인 중인 자료와 아직 판정하지 않은 X · AI 출처 자료.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub kind: ItemKind,
    pub id: String,
    pub batch: String,
    pub title: String,
    pub date: String,
    pub verification: String,
    pub source_kind: String,
}

pub fn pending(conn: &Connection, limit: usize) -> Result<(usize, Vec<Pending>)> {
    let base = "FROM intel_report i
        LEFT JOIN hub_item_state st ON st.item_kind='intel' AND st.item_id=i.id
        LEFT JOIN hub_item_origin o ON o.item_kind='intel' AND o.item_id=i.id
        LEFT JOIN hub_source s ON s.id=o.source
        WHERE i.state='saved' AND (coalesce(st.verification,'unverified')='checking'
          OR (coalesce(st.verification,'unverified')='unverified' AND s.kind IN ('x','ai')))";
    let total = conn.query_row(&format!("SELECT count(*) {base}"), [], |r| {
        r.get::<_, usize>(0)
    })?;
    let mut stmt = conn.prepare(&format!(
        "SELECT i.id,i.source,i.title,coalesce(nullif(i.published,''),substr(i.imported,1,10)),
           coalesce(st.verification,'unverified'),coalesce(s.kind,'') {base}
         ORDER BY coalesce(st.verification,'unverified')='checking' DESC,i.imported DESC LIMIT {limit}"
    ))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Pending {
                kind: ItemKind::Intel,
                id: r.get(0)?,
                batch: r.get(1)?,
                title: r.get(2)?,
                date: r.get(3)?,
                verification: r.get(4)?,
                source_kind: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((total, rows))
}

/// 기록(가설 · 리뷰 등)에 근거로 연결된 자료 중 반박된 것의 제목.
pub fn refuted_evidence(conn: &Connection, document: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT i.title FROM intel_report i
           JOIN hub_item_state st ON st.item_kind='intel' AND st.item_id=i.id AND st.verification='refuted'
         WHERE i.state='saved' AND i.id IN (
           SELECT item FROM intel_thesis WHERE thesis=?1
           UNION SELECT item FROM intel_document WHERE document=?1)
         UNION
         SELECT DISTINCT d.title FROM documents d
           JOIN hub_item_state st ON st.item_kind='document' AND st.item_id=d.id AND st.verification='refuted'
         WHERE d.deleted=0 AND d.id<>?1 AND d.id IN (
           SELECT json_extract(ref.value,'$.id') FROM documents me,
             json_each(me.json,'$.decision_references') ref WHERE me.id=?1)
         LIMIT 20",
    )?;
    let rows = stmt
        .query_map([document], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

// ----- 화면 -----

#[derive(Clone, Debug)]
pub(crate) struct Edit {
    item: Item,
    state: ItemState,
    saved: ItemState,
    history: Vec<Change>,
}

fn job<T: Send + 'static>(
    a: &Atlas,
    work: impl FnOnce(&mut crate::database::Database) -> Result<T> + Send + 'static,
    apply: impl FnOnce(&mut Atlas, T) + Send + 'static,
) {
    crate::library::view::job(
        a,
        move |db| Ok(work(db).map_err(|e| format!("{e:#}"))),
        move |a, result| match result {
            Ok(value) => apply(a, value),
            Err(error) => a.hub.error = error,
        },
    );
}

/// 목록 행 오른쪽의 표시: 색과 함께 글자로 쓴다.
pub(crate) fn marks(ui: &mut egui::Ui, item: &Item) {
    let weak = ui.visuals().weak_text_color();
    if item.stance != "unset" && !item.stance.is_empty() {
        let text = format!("관점 {}", label(&STANCES, &item.stance));
        ui.label(RichText::new(text).small().color(weak));
    }
    if item.nature != "unset" && !item.nature.is_empty() {
        ui.label(
            RichText::new(label(&NATURES, &item.nature))
                .small()
                .color(weak),
        );
    }
    if item.verification != "unverified" && !item.verification.is_empty() {
        let color = color(ui, &item.verification);
        crate::page_kit::status(ui, label(&VERIFICATIONS, &item.verification), color);
    }
}

pub(crate) fn color(ui: &egui::Ui, key: &str) -> egui::Color32 {
    match key {
        "confirmed" if ui.visuals().dark_mode => egui::Color32::from_rgb(110, 200, 140),
        "confirmed" => egui::Color32::from_rgb(28, 128, 70),
        "refuted" => ui.visuals().error_fg_color,
        "partly" | "checking" => ui.visuals().warn_fg_color,
        _ => ui.visuals().weak_text_color(),
    }
}

fn save(a: &Atlas, item: &Item, next: ItemState) {
    let (kind, id) = (item.kind, item.id.clone());
    job(
        a,
        move |db| set(&mut db.conn, kind, &id, &next),
        |a, changed| {
            if changed {
                a.hub.invalidate();
                a.hub.info = "검증 상태를 저장했습니다.".into();
                a.desk_hub_stale = true;
            }
        },
    );
}

/// 행 메뉴의 상태 항목. 무언가 골랐으면 참.
pub(crate) fn menu(a: &mut Atlas, ui: &mut egui::Ui, item: &Item) -> bool {
    let mut done = false;
    ui.menu_button("검증 상태", |ui| {
        for (key, text) in VERIFICATIONS {
            if ui
                .selectable_label(item.verification == key, text)
                .clicked()
            {
                let (kind, id, key) = (item.kind, item.id.clone(), key.to_owned());
                job(
                    a,
                    move |db| {
                        let mut next = get(&db.conn, kind, &id)?;
                        next.verification = key;
                        set(&mut db.conn, kind, &id, &next)
                    },
                    |a, changed| {
                        if changed {
                            a.hub.invalidate();
                            a.desk_hub_stale = true;
                        }
                    },
                );
                done = true;
            }
        }
    });
    if ui.button("상태 · 메모 편집").clicked() {
        open_editor(a, item.clone());
        done = true;
    }
    done
}

pub(crate) fn open_editor(a: &Atlas, item: Item) {
    let (kind, id) = (item.kind, item.id.clone());
    job(
        a,
        move |db| Ok((get(&db.conn, kind, &id)?, history(&db.conn, kind, &id)?)),
        move |a, (state, history)| {
            a.hub.editing = Some(Edit {
                item,
                saved: state.clone(),
                state,
                history,
            });
        },
    );
}

fn radios(ui: &mut egui::Ui, value: &mut String, list: &[(&'static str, &'static str)]) {
    ui.horizontal_wrapped(|ui| {
        for (key, text) in list {
            ui.radio_value(value, (*key).to_owned(), *text);
        }
    });
}

/// 상태 편집 창. 저장할 때만 기록한다.
pub(crate) fn editor(a: &mut Atlas, ctx: &egui::Context) {
    let Some(mut edit) = a.hub.editing.take() else {
        return;
    };
    let mut open = true;
    let mut save_now = false;
    egui::Window::new("검증 상태")
        .id(egui::Id::new("hub-state-editor"))
        .collapsible(false)
        .resizable(false)
        .default_width(520.)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label(RichText::new(&edit.item.title).strong());
            ui.weak(format!("{} · {}", edit.item.kind.label(), edit.item.date));
            ui.add_space(6.);
            ui.label("검증");
            radios(ui, &mut edit.state.verification, &VERIFICATIONS);
            ui.label("성격");
            radios(ui, &mut edit.state.nature, &NATURES);
            ui.label("관점");
            radios(ui, &mut edit.state.stance, &STANCES);
            ui.label("메모");
            ui.add(
                egui::TextEdit::multiline(&mut edit.state.note)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text("무엇으로 확인했는지, 무엇이 틀렸는지"),
            );
            ui.horizontal(|ui| {
                save_now = ui
                    .add_enabled(edit.state != edit.saved, theme::primary_button(ui, "저장"))
                    .clicked();
                ui.weak("판정은 직접 고른 것만 기록합니다.");
            });
            if !edit.history.is_empty() {
                ui.separator();
                ui.label(RichText::new("바뀐 기록").strong());
                for change in edit.history.iter().take(12) {
                    ui.weak(format!(
                        "{} · {} {} → {}",
                        change.at.get(..16).unwrap_or(&change.at),
                        match change.field.as_str() {
                            "verification" => "검증",
                            "nature" => "성격",
                            "stance" => "관점",
                            _ => "메모",
                        },
                        field_label(&change.field, &change.before),
                        field_label(&change.field, &change.after)
                    ));
                }
            }
        });
    if save_now {
        save(a, &edit.item, edit.state.clone());
        return;
    }
    if open {
        a.hub.editing = Some(edit);
    }
}
