//! Run the bundled report renderer with disposable data for offline browser verification.
use investment_atlas::library::rich_report::{self, ReportSource};
use std::io::Write;

fn main() -> anyhow::Result<()> {
    if let Some(path) = std::env::args_os().nth(1) {
        let mode = std::env::args_os().nth(2);
        if mode
            .as_ref()
            .is_some_and(|arg| arg == "--visual-fixture" || arg == "--read-only")
        {
            let report = ReportSource {
                title: "반도체 공급망 투자 점검".into(),
                byline: Default::default(),
                text: std::fs::read_to_string(path)?,
                dark: true,
                summary: String::new(),
                scroll: 0,
            };
            // `--read-only` opens the post the way a saved post is read
            // (record reader), `--visual-fixture` as an editable report.
            let session = if mode.is_some_and(|arg| arg == "--read-only") {
                rich_report::read_only(report, vec![], || {})?
            } else {
                rich_report::start("visual-fixture".into(), report, vec![], || {})?
            };
            let session = if let Some(workspace) = std::env::args_os().nth(3) {
                {
                    let root = std::path::Path::new(&workspace);
                    investment_atlas::database::Database::open(root)?;
                    session.with_document(root, "visual-fixture")
                }
            } else {
                session
            };
            println!("{}", session.url("view"));
            std::io::stdout().flush()?;
            for edit in &session.edits {
                let _ = edit.result.send(Ok(()));
            }
            return Ok(());
        }
        use investment_atlas::{
            database::Database,
            intelligence::store::{self, Input},
        };
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let daily = std::env::args_os()
            .nth(2)
            .is_some_and(|arg| arg == "--daily");
        let stage = if daily {
            store::stage_daily
        } else {
            store::stage
        };
        let batches = stage(
            &mut db,
            vec![Input {
                name: "일간 리서치".into(),
                text: std::fs::read_to_string(path)?,
                json_only: false,
            }],
        )?;
        store::save_reading(&mut db, &batches)?;
        let reading = store::reading(&db.conn, &batches, None, true)?;
        if daily {
            anyhow::ensure!(
                reading.rows.len() == 1,
                "A Markdown source should save as one report"
            );
        }
        let session = rich_report::read_only(
            ReportSource {
                title: "일간 투자 리서치".into(),
                byline: Default::default(),
                text: store::reading_markdown(&reading, None),
                dark: false,
                summary: String::new(),
                scroll: 0,
            },
            reading.images,
            || {},
        )?;
        println!("{}", session.url("view"));
        std::io::stdout().flush()?;
        // Keep the fixture session alive while the browser drives it.
        loop {
            std::thread::park();
        }
    }
    let session = rich_report::start(
        "example".into(),
        ReportSource {
            title: "반도체 소재 · 증설과 수급 점검".into(),
            byline: Default::default(),
            text: include_str!("../docs/research/interactive-report-example.md").into(),
            dark: false,
            summary: String::new(),
            scroll: 0,
        },
        vec![],
        || {},
    )?;
    println!("{}", session.url("edit"));
    std::io::stdout().flush()?;
    for edit in &session.edits {
        let _ = edit.result.send(Ok(()));
    }
    Ok(())
}
