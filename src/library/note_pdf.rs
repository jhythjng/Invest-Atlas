//! Unicode text PDF export using the standard Adobe Korea1 CJK font collection.
use anyhow::Result;
use std::{
    io::{Seek, Write},
    path::Path,
};
pub fn export(path: &Path, title: &str, body: &str) -> Result<()> {
    let mut lines = vec![title.to_owned(), String::new()];
    for line in body.lines() {
        let mut text = String::new();
        let mut width = 0;
        for c in line.chars() {
            let n = if c.is_ascii() { 1 } else { 2 };
            if width + n > 88 {
                lines.push(std::mem::take(&mut text));
                width = 0
            }
            text.push(c);
            width += n
        }
        lines.push(text)
    }
    let pages = lines.chunks(46).collect::<Vec<_>>();
    let mut objects=vec!["<< /Type /Catalog /Pages 2 0 R >>".into(),format!("<< /Type /Pages /Count {} /Kids [{}] >>",pages.len(),(0..pages.len()).map(|i|format!("{} 0 R",5+2*i)).collect::<Vec<_>>().join(" ")),"<< /Type /Font /Subtype /Type0 /BaseFont /HYGoThic-Medium /Encoding /UniKS-UCS2-H /DescendantFonts [4 0 R] >>".into(),"<< /Type /Font /Subtype /CIDFontType0 /BaseFont /HYGoThic-Medium /CIDSystemInfo << /Registry (Adobe) /Ordering (Korea1) /Supplement 1 >> >>".into()];
    for (i, page) in pages.iter().enumerate() {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",6+2*i));
        let mut stream = "BT /F1 11 Tf 16 TL 44 792 Td\n".to_owned();
        for line in *page {
            stream.push('<');
            for c in line.encode_utf16() {
                use std::fmt::Write;
                write!(stream, "{c:04X}")?;
            }
            stream.push_str("> Tj T*\n");
        }
        stream.push_str("ET\n");
        objects.push(format!(
            "<< /Length {} >>\nstream\n{}endstream",
            stream.len(),
            stream
        ));
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    writeln!(file, "%PDF-1.4")?;
    let mut offsets = vec![];
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(file.stream_position()?);
        writeln!(file, "{} 0 obj\n{}\nendobj", i + 1, obj)?;
    }
    let x = file.stream_position()?;
    writeln!(file, "xref\n0 {}\n0000000000 65535 f ", objects.len() + 1)?;
    for n in offsets {
        writeln!(file, "{n:010} 00000 n ")?;
    }
    writeln!(
        file,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF",
        objects.len() + 1
    )?;
    file.persist(path)?;
    Ok(())
}
