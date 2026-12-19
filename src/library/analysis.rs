use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
pub type Meta = BTreeMap<String, Value>;
pub const FIELDS: &[(&str, &str)] = &[
    ("title", "제목"),
    ("subtitle", "부제목"),
    ("report_type", "분류"),
    ("published_date", "발행일"),
    ("institution", "증권사"),
    ("analysts", "애널리스트"),
    ("companies", "관련 기업"),
    ("industries", "산업"),
    ("topics", "매크로 주제"),
    ("tags", "태그"),
    ("collections", "컬렉션"),
    ("source_url", "원본 URL"),
    ("language", "언어"),
    ("executive_summary", "핵심 요약"),
    ("investment_opinion", "투자 의견"),
    ("opinion_change", "의견 변경"),
    ("target_price", "목표주가"),
    ("previous_target_price", "이전 목표주가"),
    ("currency", "통화"),
    ("financial_estimates", "실적 추정"),
    ("estimate_direction", "추정 변경 방향"),
    ("horizon", "투자 기간"),
    ("target_days", "목표 적용 일수"),
    ("key_arguments", "핵심 주장"),
    ("assumptions", "전제 조건"),
    ("catalysts", "촉매"),
    ("risks", "위험 요소"),
    ("monitoring_items", "추적 지표"),
    ("source_references", "원문 출처"),
    ("ai_interpretation", "AI 해석"),
    ("importance", "중요도"),
    ("rating", "사용자 평가"),
    ("confidence", "신뢰도"),
    ("status", "분석 상태"),
    ("per", "PER"),
    ("pbr", "PBR"),
    ("demand", "수요 전망"),
    ("supply", "공급 전망"),
    ("price_outlook", "가격 전망"),
    ("withdrawal", "전망 철회"),
];
pub const STATUS: &[&str] = &[
    "미분류",
    "AI 분석 대기",
    "분석 진행 중",
    "분석 완료",
    "추가 검토 필요",
    "연구 반영 완료",
    "보관됨",
];
pub const KINDS: &[&str] = &["미분류", "매크로", "산업", "종목"];
pub fn display(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Array(a) => a.iter().map(display).collect::<Vec<_>>().join(", "),
        v => v.to_string(),
    }
}
pub fn val(m: &Meta, k: &str) -> String {
    m.get(k).map(display).unwrap_or_default()
}
pub fn list(m: &Meta, k: &str) -> Vec<String> {
    match m.get(k) {
        Some(Value::Array(a)) => a
            .iter()
            .map(display)
            .filter(|s| !s.trim().is_empty())
            .collect(),
        Some(Value::String(s)) => s
            .split([',', ';', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        _ => vec![],
    }
}
pub fn field_name(k: &str) -> &str {
    FIELDS.iter().find(|f| f.0 == k).map_or(k, |f| f.1)
}
pub fn kind(s: &str) -> Result<&'static str> {
    match s.trim().to_lowercase().as_str() {
        "macro" | "매크로" | "거시경제" => Ok("매크로"),
        "industry" | "sector" | "산업" => Ok("산업"),
        "company" | "stock" | "equity" | "종목" | "기업" => Ok("종목"),
        "" | "미분류" => Ok("미분류"),
        _ => bail!("확인이 필요한 분류: {s}"),
    }
}
pub fn parsed(k: &str, s: &str) -> Result<Value> {
    let s = s.trim();
    if s.is_empty() || matches!(s, "미기재" | "null" | "N/A") {
        return Ok(Value::Null);
    }
    if k == "report_type" {
        return Ok(json!(kind(s)?));
    }
    if k == "published_date" {
        chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .context("발행일은 YYYY-MM-DD 형식입니다.")?;
    }
    if matches!(k, "target_price" | "previous_target_price" | "per" | "pbr") {
        let n = s
            .trim_end_matches('원')
            .replace(',', "")
            .parse::<f64>()
            .context("수치 확인 필요")?;
        ensure!(n.is_finite(), "유한 숫자 필요");
        return Ok(json!(n));
    }
    if k == "financial_estimates" {
        let rows: Vec<Estimate> = serde_json::from_str(s)?;
        for e in &rows {
            e.check()?
        }
        return Ok(serde_json::to_value(rows)?);
    }
    if s.starts_with('[') || s.starts_with('{') {
        return Ok(serde_json::from_str(s)?);
    }
    if matches!(
        k,
        "industries" | "companies" | "tags" | "analysts" | "topics" | "collections"
    ) {
        return Ok(json!(s
            .split([',', ';'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()));
    }
    Ok(json!(s))
}
pub fn editable(v: &Value) -> String {
    if v.is_array() || v.is_object() {
        v.to_string()
    } else {
        display(v)
    }
}
pub fn extract(text: &str) -> Result<Meta> {
    let raw = text.trim();
    let json_text = raw
        .strip_prefix("```json")
        .and_then(|s| s.trim_end().strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(raw);
    if json_text.starts_with('{') || json_text.starts_with('[') {
        let value: Value = serde_json::from_str(json_text)?;
        let o = value.as_object().context("리포트 JSON 객체 필요")?;
        ensure!(
            o.get("schema_version")
                .is_some_and(|v| v == 1 || v == "1" || v == "1.0"),
            "지원하지 않거나 누락된 schema_version"
        );
        let mut m = Meta::new();
        for &(k, _) in FIELDS {
            if let Some(v) = o.get(k).filter(|v| !v.is_null()) {
                m.insert(k.into(), v.clone());
            }
        }
        return Ok(m);
    }
    let mut m = Meta::new();
    let mut section = None;
    for line in raw.lines() {
        let line = line.trim().trim_matches('|').trim();
        if line.starts_with("# ") && !m.contains_key("title") {
            m.insert("title".into(), json!(line.trim_start_matches('#').trim()));
            continue;
        }
        let clean = line
            .trim_start_matches(['#', '-', '*', ' '])
            .replace("**", "");
        let pair = clean
            .split_once('|')
            .or_else(|| clean.split_once(':'))
            .or_else(|| clean.split_once('：'));
        if let Some((k, v)) = pair {
            let k = k.trim();
            if let Some(&(key, _)) = FIELDS.iter().find(|(key, l)| {
                *l == k
                    || *key == k
                    || (*key == "institution" && k == "기관")
                    || (*key == "title" && k == "리포트 제목")
            }) {
                let s = v.trim().trim_matches('|').trim();
                if !s.is_empty() && s != "미기재" {
                    m.insert(key.to_owned(), json!(s));
                }
                section = None;
                continue;
            }
        }
        if line.starts_with('#') {
            section = FIELDS.iter().find(|(_, l)| *l == clean.trim()).map(|p| p.0);
            continue;
        }
        if let Some(k) = section {
            let s = val(&m, k);
            m.insert(k.into(), json!(format!("{s}\n{line}").trim()));
        }
    }
    Ok(m)
}
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Estimate {
    pub company: String,
    pub fiscal_year: i32,
    pub quarter: Option<u8>,
    pub metric: String,
    #[serde(alias = "amount")]
    pub value: Option<f64>,
    pub currency: String,
    pub unit: String,
    pub basis: String,
    #[serde(alias = "type")]
    pub kind: String,
    pub page: Option<i32>,
    pub previous_value: Option<f64>,
    pub reason: String,
}
impl Estimate {
    pub fn check(&self) -> Result<()> {
        ensure!(
            (1900..=2300).contains(&self.fiscal_year)
                && self.quarter.is_none_or(|q| (1..=4).contains(&q))
                && !self.metric.trim().is_empty()
                && !self.unit.trim().is_empty()
                && self.value.is_some_and(f64::is_finite)
                && matches!(self.kind.as_str(), "estimate" | "actual"),
            "추정치의 기간·항목·단위·값·kind(estimate/actual)를 확인하세요."
        );
        Ok(())
    }
}
pub fn standardize_paste(input: &str) -> String {
    let s = input.trim();
    if s.starts_with('<') && s.contains('>') {
        let dom = scraper::Html::parse_fragment(s);
        let mut out = String::new();
        html_node(dom.tree.root(), &mut out);
        out.trim().to_owned()
    } else if s.lines().take(1).any(|l| l.contains('\t')) {
        let mut out = vec![];
        for (i, l) in s.lines().enumerate() {
            let cells = l.split('\t').collect::<Vec<_>>();
            out.push(format!("| {} |", cells.join(" | ")));
            if i == 0 {
                out.push(format!("| {} |", vec!["---"; cells.len()].join(" | ")))
            }
        }
        out.join("\n")
    } else {
        input.to_owned()
    }
}
fn html_node(node: ego_tree::NodeRef<'_, scraper::Node>, out: &mut String) {
    if let Some(t) = node.value().as_text() {
        out.push_str(t);
        return;
    }
    let name = node.value().as_element().map(|e| e.name()).unwrap_or("");
    if matches!(
        name,
        "script" | "style" | "iframe" | "object" | "embed" | "svg" | "img" | "head"
    ) {
        return;
    }
    if name == "a" {
        let url = node
            .value()
            .as_element()
            .and_then(|e| e.attr("href"))
            .unwrap_or("");
        if (url.starts_with("https://") || url.starts_with("http://"))
            && !url.contains(['\n', '\r', ')', '>'])
        {
            out.push('[');
            for c in node.children() {
                html_node(c, out)
            }
            out.push_str("](");
            out.push_str(url);
            out.push(')');
            return;
        }
    }
    let (prefix, suffix) = match name {
        "h1" => ("\n# ", "\n\n"),
        "h2" => ("\n## ", "\n\n"),
        "h3" | "h4" | "h5" | "h6" => ("\n### ", "\n\n"),
        "strong" | "b" => ("**", "**"),
        "em" | "i" => ("*", "*"),
        "li" => ("\n- ", "\n"),
        "blockquote" => ("\n> ", "\n"),
        "p" | "div" => ("", "\n\n"),
        "br" => ("", "\n"),
        "hr" => ("\n---", "\n"),
        "tr" => ("\n|", ""),
        "td" | "th" => (" ", " |"),
        "code" => ("`", "`"),
        _ => ("", ""),
    };
    out.push_str(prefix);
    for c in node.children() {
        html_node(c, out)
    }
    out.push_str(suffix);
    if name == "tr"
        && node
            .children()
            .any(|c| c.value().as_element().is_some_and(|e| e.name() == "th"))
    {
        out.push_str("\n|");
        for _ in node
            .children()
            .filter(|c| c.value().as_element().is_some_and(|e| e.name() == "th"))
        {
            out.push_str(" --- |");
        }
    }
}
pub fn readable_json(raw: &str) -> Result<String> {
    let m = extract(raw)?;
    let mut text = format!("# {}\n", val(&m, "title"));
    for &(k, label) in FIELDS {
        let Some(v) = m.get(k) else { continue };
        if k == "title" {
            continue;
        }
        text.push_str(&format!("\n## {label}\n"));
        if k == "financial_estimates" {
            text.push_str("| 기업 | 기간 | 항목 | 금액 | 통화·단위 | 기준 | 구분 | 쪽 |\n|---|---|---|---:|---|---|---|---|\n");
            for e in serde_json::from_value::<Vec<Estimate>>(v.clone())? {
                text.push_str(&format!(
                    "| {} | {} {} | {} | {} | {} {} | {} | {} | {} |\n",
                    e.company,
                    e.fiscal_year,
                    e.quarter.map(|q| format!("Q{q}")).unwrap_or("FY".into()),
                    e.metric,
                    e.value.map(|n| n.to_string()).unwrap_or_default(),
                    e.currency,
                    e.unit,
                    e.basis,
                    e.kind,
                    e.page.map(|n| n.to_string()).unwrap_or_default()
                ));
            }
        } else if let Some(values) = v.as_array() {
            for value in values {
                text.push_str(&format!("- {}\n", display(value)));
            }
        } else {
            text.push_str(&display(v));
            text.push('\n');
        }
    }
    Ok(text)
}
