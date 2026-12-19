use investment_atlas::{backup, database::Database};
use std::{fs, path::PathBuf};

fn verify(db: &Database, id: &str) -> anyhow::Result<()> {
    let review = db.document(id)?;
    assert_eq!(review.title, "원본 0.2.0 리뷰");
    assert_eq!(review.body, "한글 검증 본문");
    assert_eq!(review.expected_profit, Some(140.0));
    assert_eq!(review.reported_profit, None);
    let versions = db.versions(id)?;
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[1].document.expected_profit, Some(130.0));
    assert_eq!(
        db.setting("migration_fixture")?.as_deref(),
        Some("기존 설정")
    );
    let files = db.attachments(id)?;
    assert_eq!(files.len(), 1);
    assert_eq!(
        fs::read_to_string(db.root.join("attachments").join(&files[0].stored_name))?,
        "기존 첨부 데이터"
    );
    let schema: i64 = db
        .conn
        .pragma_query_value(None, "user_version", |row| row.get(0))?;
    assert_eq!(schema, investment_atlas::database::SCHEMA_VERSION);
    db.integrity()?;
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let root = PathBuf::from(std::env::args_os().nth(1).expect("fixture path"));
    let (id, backup_path): (String, PathBuf) =
        serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    let original = Database::open(&root.join("data"))?;
    verify(&original, &id)?;
    println!("Original 0.2.0 store opened and values, attachment, history, and setting verified.");
    backup::verify(&backup_path)?;
    let mut restored = Database::open(&root.join("restored"))?;
    backup::restore(&mut restored, &backup_path, &root.join("safety"))?;
    verify(&restored, &id)?;
    println!(
        "Original 0.2.0 backup restored and verified by Studio {}.",
        env!("CARGO_PKG_VERSION")
    );
    Ok(())
}
