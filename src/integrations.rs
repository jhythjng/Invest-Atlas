//! No network client is instantiated. Future providers must obtain explicit consent.
use crate::domain::Document;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Provider {
    OpenAI,
    Anthropic,
    Gemini,
    Ollama,
    OpenAICompatible,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AnalystRole {
    Macro,
    Industry,
    Company,
    Bull,
    Bear,
    Finance,
    Risk,
    Psychology,
    Reviewer,
}
pub trait ReviewProvider {
    fn provider(&self) -> Provider;
    fn review(&self, approved_payload: &str, role: AnalystRole) -> anyhow::Result<String>;
}
pub fn review_packet(document: &Document) -> String {
    format!("# 독립적 투자 검토 요청\n\n다음은 사용자가 작성한 가정 및 기록입니다. 사실과 해석을 구분하고 반대 증거, 누락된 정보, 반증 조건을 검토하세요. 미제공 수치나 출처를 만들지 마세요. 자동 매매 지시가 아닌 검토 의견만 작성하세요.\n\n{}",document.markdown())
}
