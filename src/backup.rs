use crate::database::{validate_connection, Database};
use crate::domain::{now, Attachment};
use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupInfo {
    pub path: PathBuf,
    pub created: String,
    pub bytes: u64,
}
#[derive(Serialize, Deserialize)]
struct Manifest {
    format: u32,
    created: String,
    attachments: Vec<Attachment>,
    hashes: BTreeMap<String, String>,
}
pub(crate) fn digest(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let n = f.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn research_hashes(c: &Connection) -> Result<Vec<String>> {
    if c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? < 2 {
        return Ok(vec![]);
    }
    let mut st = c.prepare("SELECT hash FROM research_files ORDER BY hash")?;
    let rows = st.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
fn attachment_manifest(db: &Database) -> Result<Vec<Attachment>> {
    let mut s = db.conn.prepare("SELECT json FROM attachments")?;
    let rows = s.query_map([], |r| r.get::<_, String>(0))?;
    rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
}
pub fn create(db: &Database, destination: &Path, keep: usize) -> Result<BackupInfo> {
    std::fs::create_dir_all(destination)?;
    let folder = destination.join(format!(
        "atlas-backup-{}-{}",
        chrono::Utc::now().format("%Y%m%d-%H%M%S"),
        crate::domain::id()
    ));
    std::fs::create_dir(&folder)?;
    let result = (|| -> Result<BackupInfo> {
        let mut out = Connection::open(folder.join("atlas.sqlite3"))?;
        {
            let backup = rusqlite::backup::Backup::new(&db.conn, &mut out)?;
            backup.run_to_completion(128, std::time::Duration::from_millis(5), None)?;
        }
        validate_connection(&out)?;
        let pdfs = research_hashes(&out)?;
        drop(out);
        let attachments = attachment_manifest(db)?;
        std::fs::create_dir(folder.join("attachments"))?;
        for a in &attachments {
            safe_name(&a.stored_name)?;
            std::fs::copy(
                db.root.join("attachments").join(&a.stored_name),
                folder.join("attachments").join(&a.stored_name),
            )
            .context("첨부 파일 백업 실패")?;
        }
        let mut hashes = BTreeMap::new();
        hashes.insert(
            "atlas.sqlite3".into(),
            digest(&folder.join("atlas.sqlite3"))?,
        );
        for a in &attachments {
            hashes.insert(
                a.stored_name.clone(),
                digest(&folder.join("attachments").join(&a.stored_name))?,
            );
        }
        for hash in pdfs {
            let path = crate::library::store::file_path(&db.root, &hash)?;
            let dest = folder.join("attachments").join(&hash);
            std::fs::copy(path, &dest)?;
            anyhow::ensure!(digest(&dest)? == hash, "리포트 원본 체크섬 불일치");
            hashes.insert(hash.clone(), hash);
        }
        let manifest = Manifest {
            format: 1,
            created: now(),
            attachments,
            hashes,
        };
        std::fs::write(
            folder.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
        // Only this marker makes a snapshot eligible for restore or retention.
        std::fs::write(folder.join("COMPLETE"), "InvestmentAtlas backup v1")?;
        verify(&folder)
    })();
    if result.is_ok() {
        prune(destination, keep.max(1))?;
    }
    result
}
fn safe_name(name: &str) -> Result<()> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        bail!("잘못된 첨부 경로")
    };
    Ok(())
}
pub fn verify(folder: &Path) -> Result<BackupInfo> {
    if !folder.join("COMPLETE").is_file() {
        bail!("완료되지 않은 백업입니다")
    }
    let manifest: Manifest = serde_json::from_slice(&std::fs::read(folder.join("manifest.json"))?)?;
    if manifest.format != 1 {
        bail!("지원하지 않는 백업 형식")
    }
    if manifest.hashes.get("atlas.sqlite3") != Some(&digest(&folder.join("atlas.sqlite3"))?) {
        bail!("데이터베이스 백업 체크섬 불일치")
    }
    let c = Connection::open_with_flags(
        folder.join("atlas.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    validate_connection(&c)?;
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let app: i64 = c.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    if !(1..=crate::database::SCHEMA_VERSION).contains(&version) || app != 1229018195 {
        bail!("호환되지 않는 Investment Atlas 백업")
    }
    let mut bytes = folder.join("atlas.sqlite3").metadata()?.len();
    let mut s = c.prepare("SELECT json FROM attachments")?;
    let expected = s
        .query_map([], |r| r.get::<_, String>(0))?
        .map(|r| Ok(serde_json::from_str::<Attachment>(&r?)?))
        .collect::<Result<Vec<_>>>()?;
    if expected.len() != manifest.attachments.len() {
        bail!("첨부 목록이 일치하지 않습니다")
    }
    for a in &expected {
        safe_name(&a.stored_name)?;
        let p = folder.join("attachments").join(&a.stored_name);
        let m = std::fs::symlink_metadata(&p)?;
        if !m.is_file() || m.len() != a.bytes {
            bail!("첨부 파일 누락 또는 크기 불일치: {}", a.name)
        }
        bytes += m.len();
        if manifest.hashes.get(&a.stored_name) != Some(&digest(&p)?) {
            bail!("첨부 파일 체크섬 불일치: {}", a.name)
        }
    }
    for hash in research_hashes(&c)? {
        let path = crate::library::store::file_path(folder, &hash)?;
        let m = std::fs::symlink_metadata(&path)?;
        anyhow::ensure!(
            m.is_file() && manifest.hashes.get(&hash) == Some(&hash) && digest(&path)? == hash,
            "리포트 PDF 체크섬 불일치"
        );
        bytes += m.len();
    }
    Ok(BackupInfo {
        path: folder.to_path_buf(),
        created: manifest.created,
        bytes,
    })
}
pub fn list(root: &Path) -> Result<Vec<BackupInfo>> {
    list_prefix(root, "atlas-backup-")
}
pub fn deleted_list(root: &Path) -> Result<Vec<BackupInfo>> {
    list_prefix(root, "removed-atlas-backup-")
}
fn list_prefix(root: &Path, prefix: &str) -> Result<Vec<BackupInfo>> {
    if !root.exists() {
        return Ok(vec![]);
    }
    let mut result = vec![];
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() && entry.file_name().to_string_lossy().starts_with(prefix) {
            if let Ok(b) = verify(&entry.path()) {
                result.push(b);
            }
        }
    }
    result.sort_by(|a, b| b.created.cmp(&a.created));
    Ok(result)
}
pub fn move_to_or_from_trash(root: &Path, path: &Path, restore: bool) -> Result<()> {
    let root = root.canonicalize()?;
    let src = path.canonicalize()?;
    anyhow::ensure!(
        std::fs::symlink_metadata(path)?.file_type().is_dir() && src.parent() == Some(&root),
        "선택한 백업 폴더를 확인하세요."
    );
    let name = src
        .file_name()
        .and_then(|s| s.to_str())
        .context("백업 이름을 읽을 수 없습니다.")?;
    let target = if restore {
        name.strip_prefix("removed-")
            .filter(|s| s.starts_with("atlas-backup-"))
            .context("삭제된 백업이 아닙니다.")?
            .to_owned()
    } else {
        anyhow::ensure!(
            name.starts_with("atlas-backup-"),
            "백업 이름이 올바르지 않습니다."
        );
        format!("removed-{name}")
    };
    verify(&src)?;
    let dest = root.join(target);
    anyhow::ensure!(!dest.try_exists()?, "같은 이름의 백업이 이미 있습니다.");
    std::fs::rename(src, dest)?;
    Ok(())
}
fn prune(root: &Path, keep: usize) -> Result<()> {
    let canonical = root.canonicalize()?;
    for b in list(root)?.into_iter().skip(keep) {
        let p = b.path.canonicalize()?;
        if p.parent() == Some(canonical.as_path())
            && p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("atlas-backup-"))
        {
            std::fs::remove_dir_all(p)?;
        }
    }
    Ok(())
}
pub fn restore(db: &mut Database, source: &Path, backup_root: &Path) -> Result<BackupInfo> {
    verify(source)?;
    // Pre-restore backups have their own retention namespace and are never pruned automatically.
    let safety = create(db, &backup_root.join("before-restore"), usize::MAX)?;
    let c = Connection::open_with_flags(
        source.join("atlas.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let manifest: Manifest = serde_json::from_slice(&std::fs::read(source.join("manifest.json"))?)?;
    // Attachment filenames are immutable UUIDs; refuse conflicting content rather than overwrite it.
    for hash in research_hashes(&c)? {
        let dst = crate::library::store::file_path(&db.root, &hash)?;
        if dst.exists() {
            anyhow::ensure!(digest(&dst)? == hash, "복원 대상 PDF 충돌")
        } else {
            let stage = tempfile::NamedTempFile::new_in(db.root.join("attachments"))?;
            std::fs::copy(source.join("attachments").join(&hash), stage.path())?;
            stage.persist_noclobber(dst)?;
        }
    }
    for a in manifest.attachments {
        safe_name(&a.stored_name)?;
        let dst = db.root.join("attachments").join(&a.stored_name);
        let src = source.join("attachments").join(&a.stored_name);
        if dst.exists() {
            if std::fs::read(&dst)? != std::fs::read(&src)? {
                bail!("첨부 파일 충돌; 현재 데이터는 변경하지 않았습니다")
            }
        } else {
            std::fs::copy(src, dst)?;
        }
    }
    {
        let b = rusqlite::backup::Backup::new(&c, &mut db.conn)?;
        b.run_to_completion(128, std::time::Duration::from_millis(5), None)?;
    }
    Database::migrate(&mut db.conn)?;
    db.conn.execute(
        "INSERT OR IGNORE INTO settings VALUES('reader-chart-views-v1','[]')",
        [],
    )?;
    db.integrity()?;
    Ok(safety)
}
