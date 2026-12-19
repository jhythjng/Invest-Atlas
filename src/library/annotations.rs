use super::view::job;
use crate::{
    app::Atlas,
    domain::{id, now},
};
use anyhow::{ensure, Result};
use eframe::egui;
use rusqlite::{params, Connection};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Annotation {
    pub id: String,
    pub page: i32,
    pub kind: String,
    pub text: String,
    pub created: String,
}

pub fn list(c: &Connection, report: &str) -> Result<Vec<Annotation>> {
    let mut st=c.prepare("SELECT id,page,kind,text,created FROM research_annotations WHERE report_id=? ORDER BY page,created,id")?;
    let rows = st.query_map([report], |r| {
        Ok(Annotation {
            id: r.get(0)?,
            page: r.get(1)?,
            kind: r.get(2)?,
            text: r.get(3)?,
            created: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn add(c: &Connection, report: &str, page: i32, kind: &str, text: &str) -> Result<()> {
    ensure!(
        kind == "bookmark" || !text.trim().is_empty(),
        "주석 내용을 입력하세요."
    );
    ensure!(
        text.len() <= 64 * 1024,
        "주석은 64 KiB까지 저장할 수 있습니다."
    );
    let count=c.execute(
        "INSERT INTO research_annotations(id,report_id,page,kind,text,created)
         SELECT ?1,r.id,?2,?3,?4,?5 FROM research_reports r JOIN research_pages p ON p.hash=r.hash AND p.page=?2 WHERE r.id=?6 AND r.deleted=0",
        params![id(),page,kind,text.trim(),now(),report],
    )?;
    ensure!(count == 1, "원본 페이지를 확인하세요.");
    Ok(())
}

#[derive(Default)]
pub(super) struct Panel {
    loaded: bool,
    records: Vec<Annotation>,
    text: String,
}

pub(super) fn show(a: &mut Atlas, ui: &mut egui::Ui, report: &str, page: i32) {
    if !a.library.reader.annotations.loaded {
        a.library.reader.annotations.loaded = true;
        load(a, report);
    }
    let mut edit = None;
    ui.collapsing("북마크 · 하이라이트 · 페이지 메모",|ui|{
        ui.horizontal_wrapped(|ui|{
            if ui.button("현재 쪽 북마크").clicked(){edit=Some(("bookmark","".into()));}
            if ui.add_enabled(!a.library.quote.trim().is_empty(),egui::Button::new("선택 텍스트 강조")).clicked(){
                edit=Some(("highlight",a.library.quote.clone()));
            }
        });
        ui.add(egui::TextEdit::multiline(&mut a.library.reader.annotations.text).desired_rows(2).hint_text("현재 페이지 메모"));
        if ui.button("쪽 메모 저장").clicked(){edit=Some(("note",a.library.reader.annotations.text.clone()));}
        egui::ScrollArea::vertical().id_salt("pdf-annotation-list").max_height(200.).show(ui,|ui|{
            for annotation in a.library.reader.annotations.records.clone(){
                ui.horizontal_wrapped(|ui|{
                    if ui.link(format!("p.{}",annotation.page)).clicked(){a.library.reader.page=annotation.page;}
                    ui.label(match annotation.kind.as_str(){"bookmark"=>"북마크","highlight"=>"강조",_=>"메모"});
                    if crate::deletion::icon(ui, "주석 삭제").clicked(){
                        let id=annotation.id.clone();
                        let source=report.to_string();
                        job(a,move|db|{db.conn.execute("DELETE FROM research_annotations WHERE id=? AND report_id=?",params![id,source])?;Ok(source)},|a,source|load(a,&source));
                    }
                });
                if !annotation.text.is_empty() {
                    let text=egui::RichText::new(&annotation.text);
                    ui.label(if annotation.kind=="highlight"{text.background_color(ui.visuals().selection.bg_fill)}else{text});
                }
            }
        });
    });
    if let Some((kind, text)) = edit {
        let report = report.to_string();
        job(
            a,
            move |db| {
                add(&db.conn, &report, page, kind, &text)?;
                Ok(report)
            },
            move |a, report| {
                if a.prefs.library.selected == report && kind == "note" {
                    a.library.reader.annotations.text.clear();
                }
                load(a, &report);
            },
        );
    }
}

fn load(a: &Atlas, report: &str) {
    let report = report.to_string();
    job(
        a,
        move |db| Ok((list(&db.conn, &report)?, report)),
        |a, (records, report)| {
            if a.prefs.library.selected == report {
                a.library.reader.annotations.records = records;
            }
        },
    );
}
