//! Measure the real library query against an isolated synthetic workspace.
use investment_atlas::{
    database::Database,
    library::store::{self, Filter, Report},
};
use std::time::Instant;
fn main() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    if let Some(path) = std::env::args_os().nth(1) {
        let path = std::path::Path::new(&path);
        let started = Instant::now();
        let prepared = store::Prepared::open(path)?;
        let pages = prepared.index.sizes.len();
        let size = prepared.bytes.len();
        let hash = prepared.hash.clone();
        let prepared_ms = started.elapsed().as_millis();
        let started = Instant::now();
        anyhow::ensure!(matches!(
            store::import(&mut db, prepared, None, false)?,
            store::Imported::Created(_)
        ));
        let stored_ms = started.elapsed().as_millis();
        for page in [1, pages.div_ceil(2), pages] {
            let started = Instant::now();
            let image = investment_atlas::library::pdf::render(path, page as i32, 1024)?;
            println!(
                "page={page} image={}x{} render_ms={}",
                image.size[0],
                image.size[1],
                started.elapsed().as_millis()
            );
        }
        db.integrity()?;
        println!("pages={pages} bytes={size} prepare_ms={prepared_ms} store_ms={stored_ms} sha256={hash}");
        return Ok(());
    }
    for index in 1..=1000 {
        let mut entry = Report::new();
        entry
            .meta
            .insert("title".into(), format!("합성 연구 {index}").into());
        entry.analysis = format!(
            "## 공급망 연구\n{} 분기 수요와 계약 물량을 점검합니다.",
            index
        );
        store::save(&mut db, &entry, "합성 성능 검사")?;
        if index == 100 || index == 1000 {
            for query in ["", "공급망"] {
                let filter = Filter {
                    query: query.into(),
                    ..Default::default()
                };
                let mut ms = vec![];
                for _ in 0..7 {
                    let start = Instant::now();
                    let rows = store::listing(&db, &filter)?;
                    ms.push(start.elapsed().as_micros());
                    assert_eq!(rows.len(), index);
                }
                ms.sort();
                println!("rows={index} query={query:?} median_us={}", ms[3]);
            }
        }
    }
    Ok(())
}
