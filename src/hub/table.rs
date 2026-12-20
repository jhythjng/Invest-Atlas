//! 자료 본문의 Markdown 표에서 숫자 열을 골라 추적 지표 측정 기록으로 저장한다.
//!
//! 측정 기록은 기존 방식 그대로 `indicator`가 있는 메모 기록 한 건이다. 단위와 통화는
//! 추측하지 않는다. 사용자가 비워 두면 빈 채로 저장한다.

use crate::{
    database::Database,
    domain::{Document, Kind},
    tracking::Observation,
};
use anyhow::{ensure, Result};
use chrono::NaiveDate;

/// 한 자료에서 읽는 표와 행의 상한. 붙여 넣은 큰 글이 화면을 막지 않게 한다.
pub const MAX_TABLES: usize = 40;
pub const MAX_ROWS: usize = 2000;
/// 한 번에 저장하는 측정값 상한
pub const MAX_SAVE: usize = 500;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

fn is_delimiter(line: &str) -> bool {
    let cells = split(line);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let cell = cell.trim();
            let core = cell.trim_start_matches(':').trim_end_matches(':');
            !core.is_empty() && core.chars().all(|c| c == '-')
        })
}

/// 표 한 줄을 칸으로 나눈다. `\|`는 칸 구분이 아니다.
fn split(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = match line.strip_suffix('|') {
        Some(rest) if !rest.ends_with('\\') => rest,
        _ => line,
    };
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cell.push('|');
                chars.next();
            }
            '|' => cells.push(std::mem::take(&mut cell).trim().to_owned()),
            _ => cell.push(c),
        }
    }
    cells.push(cell.trim().to_owned());
    cells
}

/// 본문의 파이프 표를 모두 찾는다. 코드 블록 안의 표는 건너뛴다.
pub fn tables(markdown: &str) -> Vec<Table> {
    let lines = markdown.lines().collect::<Vec<_>>();
    let mut found = Vec::new();
    let mut fence: Option<&str> = None;
    let mut index = 0;
    while index < lines.len() && found.len() < MAX_TABLES {
        let line = lines[index].trim_start();
        if let Some(mark) = fence {
            if line.starts_with(mark) {
                fence = None;
            }
            index += 1;
            continue;
        }
        if line.starts_with("```") || line.starts_with("~~~") {
            fence = Some(&line[..3]);
            index += 1;
            continue;
        }
        if line.contains('|') && index + 1 < lines.len() && is_delimiter(lines[index + 1]) {
            let headers = split(line);
            let width = headers.len();
            let mut rows = Vec::new();
            index += 2;
            while index < lines.len() {
                let row = lines[index].trim();
                if row.is_empty() || !row.contains('|') {
                    break;
                }
                if rows.len() < MAX_ROWS {
                    let mut cells = split(row);
                    cells.resize(width, String::new());
                    rows.push(cells);
                }
                index += 1;
            }
            if width >= 2 && !rows.is_empty() {
                found.push(Table { headers, rows });
            }
            continue;
        }
        index += 1;
    }
    found
}

/// 칸에서 꾸밈(굵게 · 기울임 · 코드)을 걷어 낸다.
fn plain(cell: &str) -> String {
    cell.trim()
        .trim_matches(|c| c == '*' || c == '_' || c == '`')
        .trim()
        .to_owned()
}

/// 숫자 칸만 읽는다. 천 단위 쉼표, 부호, 끝의 `%`만 허용하고 나머지 글자가 있으면 읽지 않는다.
pub fn number(cell: &str) -> Option<f64> {
    let text = plain(cell);
    let text = text.strip_suffix('%').unwrap_or(&text).trim();
    let text = text.replace('−', "-");
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest.trim()),
        None => (1.0, text.strip_prefix('+').unwrap_or(&text).trim()),
    };
    if digits.is_empty() || !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let groups_ok = if whole.contains(',') {
        let mut parts = whole.split(',');
        let first = parts.next().unwrap_or_default();
        (1..=3).contains(&first.len()) && parts.all(|part| part.len() == 3)
    } else {
        true
    };
    if !groups_ok
        || !whole.chars().all(|c| c.is_ascii_digit() || c == ',')
        || !fraction.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let value: f64 = format!("{}.{}", whole.replace(',', ""), fraction)
        .trim_end_matches('.')
        .parse()
        .ok()?;
    value.is_finite().then_some(sign * value)
}

/// 날짜 칸을 읽는다. 연 · 월 · 일이 모두 있어야 한다(분기나 연도만은 읽지 않는다).
pub fn date(cell: &str) -> Option<NaiveDate> {
    let text = plain(cell);
    let text = text.trim_end_matches('.').trim();
    let korean = text
        .replace("년", "-")
        .replace("월", "-")
        .replace("일", "")
        .replace(' ', "");
    for candidate in [text.to_owned(), korean] {
        for format in ["%Y-%m-%d", "%Y.%m.%d", "%Y/%m/%d", "%Y. %m. %d"] {
            if let Ok(day) = NaiveDate::parse_from_str(candidate.trim_end_matches('-'), format) {
                return Some(day);
            }
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dates {
    /// 표의 날짜 열
    Column(usize),
    /// 모든 행에 같은 날짜
    Fixed(NaiveDate),
}

/// 사용자가 고른 열과 이름. 단위는 저장할 때 따로 받는다.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub name: String,
    pub value: usize,
    /// 행마다 지표 이름을 나누는 열(예: 매출, 영업이익)
    pub label: Option<usize>,
    pub dates: Dates,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub row: usize,
    pub date: NaiveDate,
    pub name: String,
    pub value: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    pub points: Vec<Point>,
    /// (행 번호, 이유)
    pub skipped: Vec<(usize, &'static str)>,
}

/// 저장 전에 보여 줄 측정값과 건너뛴 행.
pub fn preview(table: &Table, plan: &Plan) -> Preview {
    let mut result = Preview::default();
    let base = plan.name.trim();
    for (index, row) in table.rows.iter().enumerate() {
        let cell = |column: usize| row.get(column).map(String::as_str).unwrap_or_default();
        let Some(value) = number(cell(plan.value)) else {
            result.skipped.push((index + 1, "값이 숫자가 아님"));
            continue;
        };
        let day = match plan.dates {
            Dates::Fixed(day) => Some(day),
            Dates::Column(column) => date(cell(column)),
        };
        let Some(day) = day else {
            result.skipped.push((index + 1, "날짜를 읽지 못함"));
            continue;
        };
        let label = plan.label.map(|column| plain(cell(column)));
        let name = match (base, label.as_deref()) {
            (_, Some("")) | ("", None) => {
                result.skipped.push((index + 1, "지표 이름이 비어 있음"));
                continue;
            }
            ("", Some(label)) => label.to_owned(),
            (base, Some(label)) => format!("{base} · {label}"),
            (base, None) => base.to_owned(),
        };
        result.points.push(Point {
            row: index + 1,
            date: day,
            name: name.chars().take(120).collect(),
            value,
        });
    }
    result
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub saved: usize,
    /// 같은 날짜 · 이름 · 단위 · 값 · 종목의 측정 기록이 이미 있어 건너뛴 건수
    pub existing: usize,
}

/// 측정값을 메모 기록으로 저장한다. 한 트랜잭션이라 중간에 실패하면 하나도 남지 않는다.
pub fn save(
    db: &mut Database,
    points: &[Point],
    unit: &str,
    stock: Option<&str>,
    source_title: &str,
) -> Result<Saved> {
    ensure!(!points.is_empty(), "저장할 측정값이 없습니다.");
    ensure!(
        points.len() <= MAX_SAVE,
        "한 번에 {MAX_SAVE}건까지 저장합니다."
    );
    let unit = unit.trim();
    let source = source_title.replace(['\r', '\n'], " ");
    let source: String = source.trim().chars().take(120).collect();
    let tx = db.conn.transaction()?;
    let mut result = Saved::default();
    for point in points {
        ensure!(point.value.is_finite(), "숫자가 아닌 값이 있습니다.");
        let date = point.date.format("%Y-%m-%d").to_string();
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM documents d WHERE d.deleted=0 AND d.date=?1
               AND json_extract(d.json,'$.indicator.name')=?2
               AND coalesce(json_extract(d.json,'$.indicator.unit'),'')=?3
               AND json_extract(d.json,'$.indicator.value')=?4
               AND (?5 IS NULL AND NOT EXISTS(SELECT 1 FROM entity_links l WHERE l.document_id=d.id)
                    OR EXISTS(SELECT 1 FROM entity_links l WHERE l.document_id=d.id AND l.stock_id=?5)))",
            rusqlite::params![date, point.name, unit, point.value, stock],
            |r| r.get(0),
        )?;
        if exists {
            result.existing += 1;
            continue;
        }
        let mut doc = Document::new(Kind::Note);
        doc.title = format!("{} 측정값", point.name);
        doc.date = date;
        doc.body = if source.is_empty() {
            "자료의 표에서 가져온 측정값입니다.".into()
        } else {
            format!(
                "자료 「{source}」의 표 {}행에서 가져온 측정값입니다.",
                point.row
            )
        };
        doc.indicator = Some(Observation {
            name: point.name.clone(),
            unit: unit.to_owned(),
            value: Some(point.value),
        });
        doc.stock_ids = stock.map(|id| vec![id.to_owned()]).unwrap_or_default();
        Database::write_document(&tx, &doc, "표에서 추적 지표 가져오기")?;
        result.saved += 1;
    }
    tx.commit()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "앞 문단\n\n| 날짜 | 지표 | 값 |\n| --- | :--- | ---: |\n| 2026-01-31 | DRAM 현물 | 3.25 |\n| 2026.02.28 | DRAM 현물 | **3.40** |\n| 2026Q1 | DRAM 현물 | 3.5 |\n| 2026-04-30 | DRAM 현물 | 미정 |\n\n```\n| a | b |\n| - | - |\n| 1 | 2 |\n```\n";

    #[test]
    fn finds_tables_outside_code_blocks() {
        let found = tables(SAMPLE);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].headers, ["날짜", "지표", "값"]);
        assert_eq!(found[0].rows.len(), 4);
        assert_eq!(
            split(r"| a \| b | c |"),
            vec!["a | b".to_owned(), "c".to_owned()]
        );
    }

    #[test]
    fn numbers_are_read_strictly() {
        assert_eq!(number("1,234.5"), Some(1234.5));
        assert_eq!(number("−3.2%"), Some(-3.2));
        assert_eq!(number("+12"), Some(12.));
        assert_eq!(number("**7**"), Some(7.));
        for bad in [
            "12.3조", "1,23", "2024년", "", "abc", "1.2.3", "NaN", "inf", "-",
        ] {
            assert_eq!(number(bad), None, "{bad}");
        }
    }

    #[test]
    fn dates_need_a_day() {
        let day = NaiveDate::from_ymd_opt(2026, 3, 5);
        for text in [
            "2026-03-05",
            "2026.03.05",
            "2026/3/5",
            "2026년 3월 5일",
            "2026. 3. 5.",
        ] {
            assert_eq!(date(text), day, "{text}");
        }
        for bad in ["2026Q1", "2026", "2026-03", "3월"] {
            assert_eq!(date(bad), None, "{bad}");
        }
    }

    #[test]
    fn preview_lists_points_and_reasons() {
        let table = &tables(SAMPLE)[0];
        let plan = Plan {
            name: String::new(),
            value: 2,
            label: Some(1),
            dates: Dates::Column(0),
        };
        let result = preview(table, &plan);
        assert_eq!(result.points.len(), 2);
        assert_eq!(result.points[1].name, "DRAM 현물");
        assert_eq!(result.points[1].value, 3.4);
        assert_eq!(
            result.skipped,
            vec![(3, "날짜를 읽지 못함"), (4, "값이 숫자가 아님")]
        );
        let fixed = preview(
            table,
            &Plan {
                name: "가격".into(),
                value: 2,
                label: None,
                dates: Dates::Fixed(NaiveDate::from_ymd_opt(2026, 5, 1).unwrap()),
            },
        );
        assert_eq!(fixed.points.len(), 3);
        assert!(fixed.points.iter().all(|p| p.name == "가격"));
    }

    #[test]
    fn strange_input_does_not_panic() {
        let long = "| a | b |\n|---|---|\n".to_owned() + &"| 1 | 2 |\n".repeat(5000);
        assert_eq!(tables(&long)[0].rows.len(), MAX_ROWS);
        let odd = "| 🎉 | \u{0} |\n| --- | --- |\n| 가\u{0}나 | 1 |\n|";
        assert_eq!(tables(odd).len(), 1);
        assert!(tables("|\n|").is_empty());
        assert!(tables("| --- |").is_empty());
    }
}
