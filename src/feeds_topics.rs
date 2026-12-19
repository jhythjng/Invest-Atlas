//! 구독 분류: 채널과 블로그를 투자 주제별로 나눈다.
//!
//! 이름과 소개, 최근 글의 제목, 게시판(카테고리), 태그에서 주제 낱말을 찾아 점수를 매긴다.
//! 판정은 이 PC 안에서만 하며 글을 외부 AI나 서버로 보내지 않는다.
use crate::feeds::Feed;
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::HashMap, sync::OnceLock};

/// 판정 규칙의 판. 규칙이 바뀌면 올려서 자동 분류된 구독을 다시 판정한다.
pub const RULES: u32 = 1;
/// 판정에 쓰는 최근 글 수.
const RECENT: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Semiconductor,
    Bio,
    Battery,
    Energy,
    Industry,
    Consumer,
    RealEstate,
    Macro,
    Overseas,
    Value,
    Other,
    Unsorted,
}

impl Topic {
    /// 화면에 보이는 순서.
    pub const ALL: [Topic; 12] = [
        Topic::Semiconductor,
        Topic::Bio,
        Topic::Battery,
        Topic::Energy,
        Topic::Industry,
        Topic::Consumer,
        Topic::RealEstate,
        Topic::Macro,
        Topic::Overseas,
        Topic::Value,
        Topic::Other,
        Topic::Unsorted,
    ];

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Topic::Semiconductor, false) => "반도체·IT",
            (Topic::Semiconductor, true) => "Chips & IT",
            (Topic::Bio, false) => "바이오·헬스케어",
            (Topic::Bio, true) => "Bio & healthcare",
            (Topic::Battery, false) => "2차전지·자동차",
            (Topic::Battery, true) => "Batteries & autos",
            (Topic::Energy, false) => "전력·에너지",
            (Topic::Energy, true) => "Power & energy",
            (Topic::Industry, false) => "산업·소재",
            (Topic::Industry, true) => "Industrials & materials",
            (Topic::Consumer, false) => "소비·콘텐츠",
            (Topic::Consumer, true) => "Consumer & content",
            (Topic::RealEstate, false) => "부동산",
            (Topic::RealEstate, true) => "Real estate",
            (Topic::Macro, false) => "거시·시황",
            (Topic::Macro, true) => "Macro & markets",
            (Topic::Overseas, false) => "해외주식",
            (Topic::Overseas, true) => "Overseas stocks",
            (Topic::Value, false) => "기업분석·가치투자",
            (Topic::Value, true) => "Company analysis & value",
            (Topic::Other, false) => "투자 외·기타",
            (Topic::Other, true) => "Non-investment & other",
            (Topic::Unsorted, false) => "미분류",
            (Topic::Unsorted, true) => "Unsorted",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Topic::Semiconductor => "semiconductor",
            Topic::Bio => "bio",
            Topic::Battery => "battery",
            Topic::Energy => "energy",
            Topic::Industry => "industry",
            Topic::Consumer => "consumer",
            Topic::RealEstate => "real_estate",
            Topic::Macro => "macro",
            Topic::Overseas => "overseas",
            Topic::Value => "value",
            Topic::Other => "other",
            Topic::Unsorted => "unsorted",
        }
    }

    /// 목록 파일의 분류 이름을 읽는다. 띄어쓰기와 `·`, `/` 같은 구분자, 대소문자는 가리지 않고
    /// 앞쪽 이름만 쓴 줄임(예: `반도체`, `거시`)도 받는다. 모르는 이름은 `None`이다.
    pub fn parse(text: &str) -> Option<Topic> {
        let wanted = squeeze(text);
        if wanted.is_empty() {
            return None;
        }
        Topic::ALL.into_iter().find(|topic| {
            let names = [topic.label(false), topic.label(true), topic.key()];
            names.iter().any(|name| squeeze(name) == wanted)
                || ALIASES
                    .iter()
                    .any(|(alias, aliased)| aliased == topic && squeeze(alias) == wanted)
        })
    }
}

/// 분류 이름의 다른 표기.
const ALIASES: [(&str, Topic); 24] = [
    ("반도체", Topic::Semiconductor),
    ("IT", Topic::Semiconductor),
    ("반도체IT", Topic::Semiconductor),
    ("바이오", Topic::Bio),
    ("헬스케어", Topic::Bio),
    ("제약바이오", Topic::Bio),
    ("2차전지", Topic::Battery),
    ("이차전지", Topic::Battery),
    ("자동차", Topic::Battery),
    ("전력", Topic::Energy),
    ("에너지", Topic::Energy),
    ("산업", Topic::Industry),
    ("소재", Topic::Industry),
    ("소비", Topic::Consumer),
    ("콘텐츠", Topic::Consumer),
    ("거시", Topic::Macro),
    ("시황", Topic::Macro),
    ("매크로", Topic::Macro),
    ("해외", Topic::Overseas),
    ("미국주식", Topic::Overseas),
    ("기업분석", Topic::Value),
    ("가치투자", Topic::Value),
    ("투자외", Topic::Other),
    ("기타", Topic::Other),
];

/// 공백과 구분 기호를 빼고 소문자로.
fn squeeze(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !"·・.,/|&-_+()[]".contains(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// 저장된 분류를 읽는다. 다음 판에서 생긴 이름처럼 모르는 값은 판정 전으로 본다.
pub(crate) fn lenient<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Topic>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(input)?;
    Ok(value
        .as_ref()
        .and_then(serde_json::Value::as_str)
        .and_then(|key| Topic::ALL.into_iter().find(|topic| topic.key() == key)))
}

/// 낱말이 가리키는 쪽.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Topic(Topic),
    /// 주식 · 투자 이야기임을 알려 주는 일반 낱말.
    Invest,
    /// 다른 낱말의 일부로 잘못 잡히지 않게 덮는 말 (`유가증권`의 `유가`).
    Mask,
}

use Group::{Invest, Mask};
use Topic::*;

const fn t(topic: Topic) -> Group {
    Group::Topic(topic)
}

/// (낱말, 쪽, 무게). 한글 낱말은 띄어쓰기를 뺀 글에서 앞에서부터 가장 긴 것을 겹치지 않게,
/// 영문 낱말은 앞뒤가 끊긴 단어로 찾는다.
const WORDS: &[(&str, Group, f32)] = &[
    // 반도체 · IT
    ("반도체", t(Semiconductor), 2.),
    ("메모리", t(Semiconductor), 2.),
    ("디램", t(Semiconductor), 2.),
    ("dram", t(Semiconductor), 2.),
    ("낸드", t(Semiconductor), 2.),
    ("nand", t(Semiconductor), 2.),
    ("hbm", t(Semiconductor), 2.),
    ("파운드리", t(Semiconductor), 2.),
    ("팹리스", t(Semiconductor), 2.),
    ("웨이퍼", t(Semiconductor), 2.),
    ("후공정", t(Semiconductor), 2.),
    ("전공정", t(Semiconductor), 2.),
    ("패키징", t(Semiconductor), 1.),
    ("tsmc", t(Semiconductor), 2.),
    ("하이닉스", t(Semiconductor), 2.),
    ("엔비디아", t(Semiconductor), 1.5),
    ("nvidia", t(Semiconductor), 1.5),
    ("마이크론", t(Semiconductor), 2.),
    ("asml", t(Semiconductor), 2.),
    ("퀀텀", t(Semiconductor), 1.5),
    ("양자컴퓨", t(Semiconductor), 2.),
    ("gpu", t(Semiconductor), 2.),
    ("데이터센터", t(Semiconductor), 1.5),
    ("인공지능", t(Semiconductor), 1.5),
    ("ai", t(Semiconductor), 1.),
    ("it", t(Semiconductor), 1.),
    ("소부장", t(Semiconductor), 1.),
    ("칩", t(Semiconductor), 1.),
    ("소프트웨어", t(Semiconductor), 1.5),
    ("클라우드", t(Semiconductor), 1.5),
    ("디스플레이", t(Semiconductor), 1.5),
    ("oled", t(Semiconductor), 1.5),
    ("스마트폰", t(Semiconductor), 1.),
    ("서버", t(Semiconductor), 1.),
    ("pcb", t(Semiconductor), 1.5),
    ("기판", t(Semiconductor), 1.),
    ("mlcc", t(Semiconductor), 1.5),
    ("테크", t(Semiconductor), 0.5),
    ("메타버스", t(Semiconductor), 1.),
    ("삼성전자", t(Semiconductor), 1.),
    ("통신", t(Semiconductor), 0.5),
    // 바이오 · 헬스케어
    ("바이오", t(Bio), 2.),
    ("제약", t(Bio), 2.),
    ("신약", t(Bio), 2.),
    ("임상", t(Bio), 2.),
    ("헬스케어", t(Bio), 2.),
    ("healthcare", t(Bio), 2.),
    ("bio", t(Bio), 1.5),
    ("의료기기", t(Bio), 2.),
    ("항암", t(Bio), 2.),
    ("치료제", t(Bio), 2.),
    ("바이오시밀러", t(Bio), 2.),
    ("기술이전", t(Bio), 2.),
    ("항체", t(Bio), 2.),
    ("adc", t(Bio), 2.),
    ("cdmo", t(Bio), 2.),
    ("cro", t(Bio), 1.),
    ("fda", t(Bio), 2.),
    ("의약품", t(Bio), 2.),
    ("톡신", t(Bio), 2.),
    ("보툴리눔", t(Bio), 2.),
    ("알츠하이머", t(Bio), 2.),
    ("유전자", t(Bio), 1.5),
    ("세포치료", t(Bio), 2.),
    ("백신", t(Bio), 1.5),
    ("mrna", t(Bio), 2.),
    ("glp", t(Bio), 2.),
    ("비만", t(Bio), 1.),
    ("의료", t(Bio), 1.),
    ("병원", t(Bio), 0.5),
    ("진단", t(Bio), 0.5),
    ("질환", t(Bio), 1.),
    ("환자", t(Bio), 1.),
    ("파이프라인", t(Bio), 1.),
    ("미용의료", t(Bio), 1.5),
    ("에스테틱", t(Bio), 1.5),
    ("임플란트", t(Bio), 1.),
    ("면역", t(Bio), 1.),
    ("asco", t(Bio), 2.),
    ("aacr", t(Bio), 2.),
    ("펩타이드", t(Bio), 1.5),
    // 2차전지 · 자동차
    ("2차전지", t(Battery), 2.),
    ("이차전지", t(Battery), 2.),
    ("배터리", t(Battery), 2.),
    ("양극재", t(Battery), 2.),
    ("음극재", t(Battery), 2.),
    ("전해질", t(Battery), 2.),
    ("전해액", t(Battery), 2.),
    ("분리막", t(Battery), 2.),
    ("리튬", t(Battery), 2.),
    ("전고체", t(Battery), 2.),
    ("전구체", t(Battery), 2.),
    ("동박", t(Battery), 2.),
    ("전기차", t(Battery), 2.),
    ("완성차", t(Battery), 2.),
    ("자동차", t(Battery), 2.),
    ("자율주행", t(Battery), 2.),
    ("현대차", t(Battery), 2.),
    ("기아", t(Battery), 1.),
    ("테슬라", t(Battery), 1.),
    ("lfp", t(Battery), 2.),
    ("ncm", t(Battery), 2.),
    ("ev", t(Battery), 1.),
    ("니켈", t(Battery), 1.),
    ("코발트", t(Battery), 1.),
    ("타이어", t(Battery), 1.),
    ("모빌리티", t(Battery), 1.),
    ("충전", t(Battery), 0.5),
    ("하이브리드", t(Battery), 1.),
    ("에코프로", t(Battery), 2.),
    ("엔솔", t(Battery), 2.),
    ("삼성sdi", t(Battery), 2.),
    // 전력 · 에너지
    ("전력", t(Energy), 2.),
    ("변압기", t(Energy), 2.),
    ("전선", t(Energy), 1.),
    ("원전", t(Energy), 2.),
    ("원자력", t(Energy), 2.),
    ("smr", t(Energy), 2.),
    ("태양광", t(Energy), 2.),
    ("풍력", t(Energy), 2.),
    ("신재생", t(Energy), 2.),
    ("재생에너지", t(Energy), 2.),
    ("수소", t(Energy), 2.),
    ("송전", t(Energy), 2.),
    ("배전", t(Energy), 2.),
    ("연료전지", t(Energy), 2.),
    ("우라늄", t(Energy), 2.),
    ("lng", t(Energy), 2.),
    ("정유", t(Energy), 2.),
    ("ess", t(Energy), 1.5),
    ("발전소", t(Energy), 2.),
    ("발전기", t(Energy), 1.5),
    ("가스터빈", t(Energy), 2.),
    ("hvdc", t(Energy), 2.),
    ("에너지", t(Energy), 1.),
    ("가스", t(Energy), 1.),
    ("유가", t(Energy), 1.),
    ("석유", t(Energy), 1.),
    ("원유", t(Energy), 1.),
    ("한전", t(Energy), 1.5),
    ("한국전력", t(Energy), 2.),
    ("전기요금", t(Energy), 1.5),
    ("탄소", t(Energy), 1.),
    ("석탄", t(Energy), 1.),
    ("그리드", t(Energy), 1.),
    // 산업 · 소재
    ("철강", t(Industry), 2.),
    ("조선", t(Industry), 2.),
    ("방산", t(Industry), 2.),
    ("방위산업", t(Industry), 2.),
    ("화학", t(Industry), 2.),
    ("석유화학", t(Industry), 2.),
    ("비철", t(Industry), 2.),
    ("구리", t(Industry), 1.5),
    ("알루미늄", t(Industry), 1.5),
    ("해운", t(Industry), 2.),
    ("기계", t(Industry), 1.5),
    ("우주", t(Industry), 1.5),
    ("항공", t(Industry), 1.),
    ("로봇", t(Industry), 1.5),
    ("시멘트", t(Industry), 2.),
    ("소재", t(Industry), 1.5),
    ("플랜트", t(Industry), 1.5),
    ("hscode", t(Industry), 2.),
    ("hs코드", t(Industry), 2.),
    ("산업", t(Industry), 1.5),
    ("산업분석", t(Industry), 2.),
    ("제조업", t(Industry), 1.),
    ("건설", t(Industry), 1.),
    ("물류", t(Industry), 1.),
    ("운송", t(Industry), 1.),
    ("섬유", t(Industry), 1.),
    ("제지", t(Industry), 1.),
    ("부품", t(Industry), 0.5),
    ("수출", t(Industry), 0.5),
    ("수출입", t(Industry), 1.),
    ("밸류체인", t(Industry), 1.),
    ("공급망", t(Industry), 1.),
    ("인프라", t(Industry), 1.),
    ("자동화", t(Industry), 1.),
    ("장비", t(Industry), 0.5),
    // 소비 · 콘텐츠
    ("화장품", t(Consumer), 2.),
    ("뷰티", t(Consumer), 1.5),
    ("음식료", t(Consumer), 2.),
    ("식품", t(Consumer), 2.),
    ("라면", t(Consumer), 1.5),
    ("유통", t(Consumer), 2.),
    ("리테일", t(Consumer), 2.),
    ("편의점", t(Consumer), 2.),
    ("백화점", t(Consumer), 2.),
    ("면세", t(Consumer), 2.),
    ("의류", t(Consumer), 1.5),
    ("패션", t(Consumer), 1.),
    ("엔터", t(Consumer), 2.),
    ("게임", t(Consumer), 2.),
    ("콘텐츠", t(Consumer), 2.),
    ("컨텐츠", t(Consumer), 2.),
    ("미디어", t(Consumer), 1.5),
    ("웹툰", t(Consumer), 2.),
    ("드라마", t(Consumer), 1.),
    ("케이팝", t(Consumer), 2.),
    ("k팝", t(Consumer), 2.),
    ("kpop", t(Consumer), 2.),
    ("아이돌", t(Consumer), 1.5),
    ("카지노", t(Consumer), 2.),
    ("컨슈머", t(Consumer), 2.),
    ("소비재", t(Consumer), 2.),
    ("주류", t(Consumer), 1.5),
    ("담배", t(Consumer), 1.5),
    ("외식", t(Consumer), 1.5),
    ("프랜차이즈", t(Consumer), 1.5),
    ("이커머스", t(Consumer), 2.),
    ("쿠팡", t(Consumer), 1.5),
    ("하이브", t(Consumer), 1.5),
    ("음반", t(Consumer), 1.5),
    ("넷플릭스", t(Consumer), 1.),
    ("ott", t(Consumer), 1.5),
    ("브랜드", t(Consumer), 0.5),
    ("소비", t(Consumer), 0.5),
    ("내수", t(Consumer), 1.),
    ("광고", t(Consumer), 0.5),
    // 부동산
    ("부동산", t(RealEstate), 2.),
    ("아파트", t(RealEstate), 2.),
    ("분양", t(RealEstate), 2.),
    ("청약", t(RealEstate), 2.),
    ("재건축", t(RealEstate), 2.),
    ("재개발", t(RealEstate), 2.),
    ("정비구역", t(RealEstate), 2.),
    ("정비사업", t(RealEstate), 2.),
    ("집값", t(RealEstate), 2.),
    ("전세", t(RealEstate), 2.),
    ("월세", t(RealEstate), 1.5),
    ("매매가", t(RealEstate), 1.5),
    ("갭투자", t(RealEstate), 2.),
    ("입주", t(RealEstate), 1.5),
    ("오피스텔", t(RealEstate), 2.),
    ("주택", t(RealEstate), 1.5),
    ("리츠", t(RealEstate), 1.5),
    ("경매", t(RealEstate), 1.5),
    ("토지", t(RealEstate), 1.5),
    ("상가", t(RealEstate), 1.5),
    ("빌라", t(RealEstate), 1.5),
    ("신도시", t(RealEstate), 2.),
    ("택지", t(RealEstate), 2.),
    ("공시가격", t(RealEstate), 2.),
    ("종부세", t(RealEstate), 2.),
    ("양도세", t(RealEstate), 1.5),
    ("취득세", t(RealEstate), 1.5),
    ("임대", t(RealEstate), 1.),
    ("역세권", t(RealEstate), 1.5),
    ("학군", t(RealEstate), 1.),
    ("시공사", t(RealEstate), 1.5),
    // 거시 · 시황
    ("매크로", t(Macro), 2.),
    ("macro", t(Macro), 2.),
    ("거시", t(Macro), 2.),
    ("시황", t(Macro), 2.),
    ("금리", t(Macro), 2.),
    ("환율", t(Macro), 2.),
    ("연준", t(Macro), 2.),
    ("fed", t(Macro), 2.),
    ("fomc", t(Macro), 2.),
    ("cpi", t(Macro), 2.),
    ("ppi", t(Macro), 2.),
    ("pce", t(Macro), 2.),
    ("인플레", t(Macro), 2.),
    ("디플레", t(Macro), 2.),
    ("국채", t(Macro), 2.),
    ("채권", t(Macro), 2.),
    ("금통위", t(Macro), 2.),
    ("한국은행", t(Macro), 2.),
    ("파월", t(Macro), 2.),
    ("고용", t(Macro), 1.),
    ("실업률", t(Macro), 2.),
    ("gdp", t(Macro), 2.),
    ("경기침체", t(Macro), 2.),
    ("리세션", t(Macro), 2.),
    ("유동성", t(Macro), 2.),
    ("달러", t(Macro), 1.5),
    ("엔화", t(Macro), 1.5),
    ("위안", t(Macro), 1.5),
    ("증시", t(Macro), 1.5),
    ("장마감", t(Macro), 2.),
    ("시장전망", t(Macro), 2.),
    ("자산배분", t(Macro), 2.),
    ("금융시장", t(Macro), 2.),
    ("국제금융", t(Macro), 2.),
    ("관세", t(Macro), 1.5),
    ("소비자물가", t(Macro), 2.),
    ("물가", t(Macro), 1.5),
    ("경제", t(Macro), 0.5),
    ("경기", t(Macro), 1.),
    ("코스피", t(Macro), 1.),
    ("코스닥", t(Macro), 1.),
    ("지수", t(Macro), 1.),
    ("원자재", t(Macro), 1.),
    ("금값", t(Macro), 1.5),
    ("중국", t(Macro), 0.5),
    ("글로벌", t(Macro), 0.5),
    ("투자전략", t(Macro), 1.5),
    ("전략", t(Macro), 0.5),
    ("변동성", t(Macro), 1.),
    ("vix", t(Macro), 1.5),
    ("감마", t(Macro), 1.),
    ("헤지", t(Macro), 1.),
    ("hedge", t(Macro), 1.),
    ("옵션", t(Macro), 1.),
    ("주간", t(Macro), 0.5),
    ("브리핑", t(Macro), 1.),
    ("통화량", t(Macro), 2.),
    ("경상수지", t(Macro), 2.),
    ("경상흑자", t(Macro), 2.),
    ("무역수지", t(Macro), 2.),
    ("재정", t(Macro), 1.),
    ("예산", t(Macro), 1.),
    ("은행", t(Macro), 0.5),
    ("market", t(Macro), 1.),
    // 해외주식
    ("미국주식", t(Overseas), 2.),
    ("미주식", t(Overseas), 2.),
    ("미장", t(Overseas), 2.),
    ("해외주식", t(Overseas), 2.),
    ("미국etf", t(Overseas), 2.),
    ("미국배당", t(Overseas), 2.),
    ("서학개미", t(Overseas), 2.),
    ("나스닥", t(Overseas), 1.),
    ("s&p", t(Overseas), 1.),
    ("뉴욕증시", t(Overseas), 1.5),
    ("미국증시", t(Overseas), 1.5),
    ("월가", t(Overseas), 1.5),
    ("빅테크", t(Overseas), 1.5),
    ("애플", t(Overseas), 1.5),
    ("마이크로소프트", t(Overseas), 1.5),
    ("아마존", t(Overseas), 1.5),
    ("알파벳", t(Overseas), 1.5),
    ("구글", t(Overseas), 1.),
    ("메타", t(Overseas), 1.),
    ("팔란티어", t(Overseas), 2.),
    ("브로드컴", t(Overseas), 1.5),
    ("코스트코", t(Overseas), 1.5),
    ("버크셔", t(Overseas), 1.5),
    ("schd", t(Overseas), 2.),
    ("qqq", t(Overseas), 2.),
    ("spy", t(Overseas), 2.),
    ("tqqq", t(Overseas), 2.),
    ("soxl", t(Overseas), 2.),
    ("voo", t(Overseas), 2.),
    ("jepi", t(Overseas), 2.),
    ("일본주식", t(Overseas), 2.),
    ("중국주식", t(Overseas), 2.),
    ("홍콩주식", t(Overseas), 2.),
    ("베트남주식", t(Overseas), 2.),
    ("인도주식", t(Overseas), 2.),
    ("월배당", t(Overseas), 1.5),
    ("미국", t(Overseas), 0.5),
    ("해외", t(Overseas), 0.5),
    // 기업분석 · 가치투자
    ("기업분석", t(Value), 2.),
    ("가치투자", t(Value), 2.),
    ("밸류에이션", t(Value), 2.),
    ("저평가", t(Value), 2.),
    ("재무제표", t(Value), 2.),
    ("사업보고서", t(Value), 2.),
    ("분기보고서", t(Value), 2.),
    ("감사보고서", t(Value), 2.),
    ("탐방", t(Value), 2.),
    ("ir", t(Value), 1.5),
    ("주주총회", t(Value), 2.),
    ("주총", t(Value), 2.),
    ("주주환원", t(Value), 2.),
    ("자사주", t(Value), 2.),
    ("스몰캡", t(Value), 2.),
    ("목표주가", t(Value), 2.),
    ("투자포인트", t(Value), 2.),
    ("종목분석", t(Value), 2.),
    ("회계", t(Value), 1.5),
    ("퀀트", t(Value), 1.5),
    ("quant", t(Value), 1.5),
    ("스크리닝", t(Value), 1.5),
    ("지주사", t(Value), 1.5),
    ("턴어라운드", t(Value), 1.5),
    ("버핏", t(Value), 1.5),
    ("buffett", t(Value), 1.5),
    ("멍거", t(Value), 1.5),
    ("munger", t(Value), 1.5),
    ("guru", t(Value), 1.),
    ("내재가치", t(Value), 2.),
    ("컨센서스", t(Value), 1.5),
    ("잠정실적", t(Value), 2.),
    ("실적발표", t(Value), 1.5),
    ("컨퍼런스콜", t(Value), 2.),
    ("컨콜", t(Value), 2.),
    ("밸류업", t(Value), 2.),
    ("행동주의", t(Value), 2.),
    ("공시", t(Value), 1.5),
    ("리포트", t(Value), 1.),
    ("기업가치", t(Value), 2.),
    ("실적", t(Value), 1.),
    ("영업이익", t(Value), 1.),
    ("매출", t(Value), 0.5),
    ("per", t(Value), 1.),
    ("pbr", t(Value), 1.5),
    ("roe", t(Value), 1.),
    ("배당", t(Value), 1.),
    ("종목", t(Value), 0.5),
    ("기업", t(Value), 0.5),
    ("분석", t(Value), 0.3),
    ("펀더멘털", t(Value), 1.),
    ("중소형주", t(Value), 1.5),
    ("소형주", t(Value), 1.5),
    ("주주", t(Value), 1.),
    ("리서치", t(Value), 1.),
    ("research", t(Value), 1.),
    ("value", t(Value), 1.),
    ("valuation", t(Value), 2.),
    // 투자 외 · 기타
    ("여행", t(Other), 2.),
    ("맛집", t(Other), 2.),
    ("카페", t(Other), 1.5),
    ("육아", t(Other), 2.),
    ("아기", t(Other), 1.5),
    ("아이랑", t(Other), 2.),
    ("아이와", t(Other), 2.),
    ("키즈", t(Other), 1.5),
    ("유아", t(Other), 1.5),
    ("레시피", t(Other), 2.),
    ("요리", t(Other), 1.5),
    ("일상", t(Other), 1.),
    ("다이어트", t(Other), 2.),
    ("운동", t(Other), 1.),
    ("러닝", t(Other), 2.),
    ("자전거", t(Other), 2.),
    ("라이딩", t(Other), 2.),
    ("마라톤", t(Other), 2.),
    ("요가", t(Other), 2.),
    ("필라테스", t(Other), 2.),
    ("수영", t(Other), 1.5),
    ("풀업", t(Other), 2.),
    ("헬스장", t(Other), 2.),
    ("캠핑", t(Other), 2.),
    ("골프", t(Other), 1.5),
    ("낚시", t(Other), 2.),
    ("등산", t(Other), 2.),
    ("호텔", t(Other), 1.5),
    ("숙소", t(Other), 2.),
    ("펜션", t(Other), 2.),
    ("리조트", t(Other), 1.5),
    ("항공권", t(Other), 2.),
    ("후기", t(Other), 0.5),
    ("리뷰", t(Other), 0.5),
    ("체험단", t(Other), 2.),
    ("협찬", t(Other), 2.),
    ("내돈내산", t(Other), 2.),
    ("꿀팁", t(Other), 1.5),
    ("꿀템", t(Other), 2.),
    ("쿠폰", t(Other), 1.5),
    ("할인", t(Other), 1.),
    ("이벤트", t(Other), 1.),
    ("공동구매", t(Other), 2.),
    ("공구", t(Other), 1.5),
    ("언박싱", t(Other), 2.),
    ("가성비", t(Other), 1.5),
    ("영화", t(Other), 1.5),
    ("국어", t(Other), 2.),
    ("학원", t(Other), 2.),
    ("수업", t(Other), 1.),
    ("입시", t(Other), 2.),
    ("수능", t(Other), 2.),
    ("내신", t(Other), 2.),
    ("건축", t(Other), 1.5),
    ("인테리어", t(Other), 2.),
    ("리모델링", t(Other), 1.5),
    ("매물", t(Other), 1.5),
    ("급매", t(Other), 1.5),
    ("공인중개", t(Other), 2.),
    ("중개사무소", t(Other), 2.),
    ("전원주택", t(Other), 2.),
    ("웨딩", t(Other), 2.),
    ("결혼", t(Other), 1.),
    ("반려", t(Other), 2.),
    ("강아지", t(Other), 2.),
    ("고양이", t(Other), 2.),
    ("코디", t(Other), 1.5),
    ("스킨케어", t(Other), 2.),
    ("메이크업", t(Other), 2.),
    ("브랜딩", t(Other), 1.5),
    ("워킹맘", t(Other), 2.),
    ("엄마", t(Other), 1.),
    ("쇼핑", t(Other), 1.5),
    ("생활", t(Other), 0.5),
    ("뉴스", t(Other), 0.3),
    // 투자 이야기임을 알려 주는 일반 낱말
    ("주식", Invest, 1.),
    ("투자", Invest, 1.),
    ("증권", Invest, 1.),
    ("주가", Invest, 1.),
    ("상장", Invest, 1.),
    ("공모주", Invest, 1.),
    ("ipo", Invest, 1.),
    ("시총", Invest, 1.),
    ("시가총액", Invest, 1.),
    ("수주", Invest, 1.),
    ("업황", Invest, 1.),
    ("수혜", Invest, 1.),
    ("관련주", Invest, 1.),
    ("대장주", Invest, 1.),
    ("테마주", Invest, 1.),
    ("etf", Invest, 1.),
    ("펀드", Invest, 1.),
    ("매수", Invest, 1.),
    ("매도", Invest, 1.),
    ("포트폴리오", Invest, 1.),
    ("재테크", Invest, 1.),
    ("금융", Invest, 1.),
    ("전망", Invest, 1.),
    ("증자", Invest, 1.),
    ("인수", Invest, 1.),
    ("합병", Invest, 1.),
    ("지분", Invest, 1.),
    ("시장", Invest, 1.),
    ("수익률", Invest, 1.),
    ("자산", Invest, 1.),
    ("stock", Invest, 1.),
    ("invest", Invest, 1.),
    ("investor", Invest, 1.),
    ("investors", Invest, 1.),
    ("investing", Invest, 1.),
    ("investment", Invest, 1.),
    // 다른 낱말의 일부로 잘못 잡히는 말
    ("유가증권", Mask, 0.),
    ("건축물", Mask, 0.),
    ("전세계", Mask, 0.),
    ("애플리케이션", Mask, 0.),
    ("기아자", Mask, 0.),
    ("헬스케어리츠", Mask, 0.),
];

/// 낱말이 투자 이야기라는 신호인지. 소비 · 부동산과 투자 외 낱말은 생활 블로그에도 흔해서 빼고,
/// 다른 주제는 무게 2인 낱말만 센다.
fn invests(group: Group, weight: f32) -> bool {
    match group {
        Invest => true,
        Group::Topic(Consumer | RealEstate | Other | Unsorted) | Mask => false,
        Group::Topic(_) => weight >= 2.,
    }
}

struct Index {
    /// 첫 글자별 한글 낱말.
    packed: HashMap<char, Vec<usize>>,
    /// 첫 글자별 영문 낱말.
    spaced: HashMap<char, Vec<usize>>,
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut packed: HashMap<char, Vec<usize>> = HashMap::new();
        let mut spaced: HashMap<char, Vec<usize>> = HashMap::new();
        for (number, (word, _, _)) in WORDS.iter().enumerate() {
            let first = word.chars().next().expect("word");
            let ascii = word.is_ascii();
            if ascii { &mut spaced } else { &mut packed }
                .entry(first)
                .or_default()
                .push(number);
        }
        Index { packed, spaced }
    })
}

/// 한 덩어리 글에서 찾은 낱말들: 주제별 점수(0~1)와 투자 신호.
#[derive(Debug, Default, Clone)]
struct Hits {
    topics: [f32; 12],
    invest: bool,
}

fn slot(topic: Topic) -> usize {
    Topic::ALL
        .iter()
        .position(|known| *known == topic)
        .expect("topic")
}

fn scan(text: &str) -> Hits {
    let lower = text.to_lowercase();
    let mut raw = [0_f32; 12];
    let mut hits = Hits::default();
    let mut seen: Vec<usize> = Vec::new();
    let index = index();
    let mut count = |number: usize, raw: &mut [f32; 12], hits: &mut Hits| {
        if seen.contains(&number) {
            return;
        }
        seen.push(number);
        let (_, group, weight) = WORDS[number];
        if invests(group, weight) {
            hits.invest = true;
        }
        if let Group::Topic(topic) = group {
            raw[slot(topic)] += weight;
        }
    };
    // 한글: 띄어쓰기를 뺀 글에서 앞에서부터 가장 긴 낱말을 겹치지 않게 센다 (`재건축` 안의
    // `건축`은 세지 않는다). 투자 신호 낱말은 겹쳐도 본다 (`투자전략` 안의 `투자`).
    let packed: Vec<char> = lower.chars().filter(|c| !c.is_whitespace()).collect();
    let mut free = 0;
    for start in 0..packed.len() {
        let Some(candidates) = index.packed.get(&packed[start]) else {
            continue;
        };
        let rest = &packed[start..];
        let fits = |number: &usize| {
            let word = WORDS[*number].0;
            word.chars().count() <= rest.len() && word.chars().zip(rest).all(|(a, b)| a == *b)
        };
        if candidates
            .iter()
            .any(|number| WORDS[*number].1 == Invest && fits(number))
        {
            hits.invest = true;
        }
        if start < free {
            continue;
        }
        let longest = candidates
            .iter()
            .copied()
            .filter(|number| WORDS[*number].1 != Invest && fits(number))
            .max_by_key(|number| WORDS[*number].0.chars().count());
        if let Some(number) = longest {
            free = start + WORDS[number].0.chars().count();
            count(number, &mut raw, &mut hits);
        }
    }
    // 영문: 단어로만. 뒤에 붙은 숫자는 받는다 (`hbm3e`, `s&p500`).
    let chars: Vec<char> = lower.chars().collect();
    for start in 0..chars.len() {
        if start > 0 && chars[start - 1].is_ascii_alphanumeric() {
            continue;
        }
        let Some(candidates) = index.spaced.get(&chars[start]) else {
            continue;
        };
        for number in candidates.iter().copied() {
            let word: Vec<char> = WORDS[number].0.chars().collect();
            let end = start + word.len();
            let whole = end <= chars.len()
                && chars[start..end] == word[..]
                && chars.get(end).is_none_or(|c| !c.is_ascii_alphabetic());
            if whole {
                count(number, &mut raw, &mut hits);
            }
        }
    }
    for (score, raw) in hits.topics.iter_mut().zip(raw) {
        *score = (raw / 2.).min(1.);
    }
    hits
}

/// 판정 근거: 주제별 점수와 투자 이야기로 보이는 글의 비율.
#[derive(Debug, Clone, Default)]
pub(crate) struct Weights {
    /// 주제별 점수 (`Topic::ALL` 순서). 최근 글에서 차지하는 비율에 이름 · 소개 점수를 더한다.
    pub scores: [f32; 12],
    /// 이름 · 소개를 빼고 최근 글에서만 낸 주제별 비율.
    pub shares: [f32; 12],
    /// 투자 이야기로 보이는 글의 비율. 이름이나 소개가 투자 이야기면 0.3을 더한다.
    pub invest: f32,
    pub posts: usize,
    /// 이름에서 주제 낱말을 하나라도 찾았는지.
    pub named: bool,
}

/// 이름 · 소개와 최근 글의 제목 · 게시판 · 태그를 낱말로 훑어 주제별 점수를 낸다.
pub(crate) fn weigh(name: &str, feed: &Feed) -> Weights {
    let posts: Vec<Hits> = feed
        .posts
        .iter()
        .take(RECENT)
        .map(|post| {
            let mut text = post.headline();
            for part in std::iter::once(&post.category).chain(&post.tags) {
                text.push('\n');
                text.push_str(part);
            }
            scan(&text)
        })
        .collect();
    let title = scan(name);
    let about = scan(&feed.description);
    let count = posts.len().max(1) as f32;
    let mut scores = [0_f32; 12];
    let mut shares = [0_f32; 12];
    for number in 0..scores.len() {
        shares[number] = posts.iter().map(|hits| hits.topics[number]).sum::<f32>() / count;
        scores[number] = shares[number] + 0.6 * title.topics[number] + 0.25 * about.topics[number];
    }
    let invest = posts.iter().filter(|hits| hits.invest).count() as f32 / count
        + if title.invest || about.invest {
            0.3
        } else {
            0.
        };
    Weights {
        scores,
        shares,
        invest,
        posts: posts.len(),
        named: title.topics.iter().any(|score| *score > 0.),
    }
}

/// 점수로 주제를 고른다. `current`는 지금 붙은 자동 분류로, 새 결과와 점수가 비슷하면 그대로
/// 두어 글이 몇 개 바뀌었다고 분류가 오락가락하지 않게 한다.
pub(crate) fn decide(weights: &Weights, current: Option<Topic>) -> Topic {
    let scores = &weights.scores;
    let invest = weights.invest;
    let other = scores[slot(Other)];
    if weights.posts == 0 && !weights.named {
        return Unsorted;
    }
    // 생활 · 홍보 글이 투자 글보다 많으면 투자 외.
    if other >= 0.25 && other > invest {
        return Other;
    }
    let investing = || {
        Topic::ALL
            .into_iter()
            .filter(|topic| !matches!(topic, Other | Unsorted))
    };
    let best = investing()
        .max_by(|a, b| scores[slot(*a)].total_cmp(&scores[slot(*b)]))
        .expect("topics");
    let top = scores[slot(best)];
    // 기업분석 · 거시 · 해외주식은 글쓰기 방식에 가까워 이름만으로도 점수가 높게 나온다. 글이 한
    // 업종에 뚜렷이 몰려 있으면 그 업종으로 본다 (`기업 분석` 이름의 2차전지 블로그). 태그가
    // 많은 글은 여러 업종에 조금씩 걸리므로 다음 업종보다 확실히 높아야 한다.
    if matches!(best, Value | Macro | Overseas) {
        let mut sectors: Vec<(Topic, f32)> = SECTORS
            .into_iter()
            .map(|topic| (topic, weights.shares[slot(topic)]))
            .collect();
        sectors.sort_by(|a, b| b.1.total_cmp(&a.1));
        let (sector, share) = sectors[0];
        let runner = sectors[1].1;
        if share >= 0.45 && share >= 0.75 * top && share >= 1.6 * runner {
            return keep(current, sector);
        }
    }
    if top < 0.15 {
        // 투자 신호가 거의 없고 생활 글만 조금 있으면 투자 외, 아니면 판단 보류.
        return if invest < 0.1 && other > 0.05 {
            Other
        } else {
            Unsorted
        };
    }
    let close = current
        .filter(|topic| investing().any(|known| known == *topic))
        .filter(|topic| scores[slot(*topic)] >= top - 0.08);
    close.unwrap_or(best)
}

/// 지금 붙은 분류가 같은 업종이면 그대로 둔다.
fn keep(current: Option<Topic>, sector: Topic) -> Topic {
    current.filter(|topic| *topic == sector).unwrap_or(sector)
}

/// 업종 주제.
const SECTORS: [Topic; 7] = [
    Semiconductor,
    Bio,
    Battery,
    Energy,
    Industry,
    Consumer,
    RealEstate,
];

/// 이름 · 소개와 최근 글로 주제를 정한다.
pub fn judge(name: &str, feed: &Feed, current: Option<Topic>) -> Topic {
    decide(&weigh(name, feed), current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::Post;

    fn feed(titles: &[&str]) -> Feed {
        Feed {
            posts: titles
                .iter()
                .map(|title| Post {
                    title: (*title).into(),
                    ..Post::default()
                })
                .collect(),
            ..Feed::default()
        }
    }

    #[test]
    fn names_from_lists_read_loosely() {
        assert_eq!(Topic::parse("반도체·IT"), Some(Semiconductor));
        assert_eq!(Topic::parse(" 반도체 / it "), Some(Semiconductor));
        assert_eq!(Topic::parse("거시"), Some(Macro));
        assert_eq!(Topic::parse("기업분석·가치투자"), Some(Value));
        assert_eq!(Topic::parse("투자 외·기타"), Some(Other));
        assert_eq!(Topic::parse("Real estate"), Some(RealEstate));
        assert_eq!(Topic::parse("우주"), None);
        assert_eq!(Topic::parse(""), None);
    }

    #[test]
    fn stored_topics_survive_and_unknown_ones_wait_for_judging() {
        #[derive(Deserialize)]
        struct Probe {
            #[serde(default, deserialize_with = "lenient")]
            topic: Option<Topic>,
        }
        let read = |json: &str| serde_json::from_str::<Probe>(json).unwrap().topic;
        assert_eq!(read(r#"{"topic":"real_estate"}"#), Some(RealEstate));
        assert_eq!(read(r#"{"topic":"space"}"#), None);
        assert_eq!(read(r#"{"topic":3}"#), None);
        assert_eq!(read("{}"), None);
        assert_eq!(serde_json::to_string(&Value).unwrap(), r#""value""#);
    }

    #[test]
    fn recent_titles_decide_the_topic() {
        let chips = feed(&[
            "HBM 수요와 메모리 업황",
            "파운드리 2분기 점검",
            "삼성전자 실적 리뷰",
        ]);
        assert_eq!(judge("투자 노트", &chips, None), Semiconductor);
        let homes = feed(&[
            "3기 신도시 청약 일정",
            "재건축 아파트 시세",
            "전세가율 정리",
        ]);
        assert_eq!(judge("메모장", &homes, None), RealEstate);
        let trips = feed(&[
            "제주 맛집 정리",
            "아이랑 캠핑 다녀온 후기",
            "호텔 조식 리뷰",
        ]);
        assert_eq!(judge("여유로운 일상", &trips, None), Other);
        let empty = Feed::default();
        assert_eq!(judge("abc", &empty, None), Unsorted);
    }

    #[test]
    fn words_inside_other_words_are_not_counted() {
        // `유가증권`은 유가가 아니고, `전세계`는 전세가 아니고, `재건축`은 건축이 아니다.
        assert_eq!(scan("유가증권시장 상장").topics[slot(Energy)], 0.);
        assert!(scan("유가증권시장 상장").invest);
        assert_eq!(scan("전세계 증시").topics[slot(RealEstate)], 0.);
        assert_eq!(scan("재건축 아파트").topics[slot(Other)], 0.);
        assert!(scan("투자전략").invest);
        // 영문 낱말은 단어로만: `said`의 ai, `ever`의 ev는 세지 않는다.
        let english = scan("he said it was clever");
        assert_eq!(english.topics[slot(Battery)], 0.);
        assert!(scan("AI반도체").topics[slot(Semiconductor)] > 0.);
    }

    #[test]
    fn a_close_score_keeps_the_topic_already_given() {
        let weights = |chips: f32, macro_: f32| {
            let mut scores = [0.; 12];
            scores[slot(Semiconductor)] = chips;
            scores[slot(Macro)] = macro_;
            Weights {
                scores,
                shares: scores,
                invest: 0.8,
                posts: 40,
                named: false,
            }
        };
        // 반도체 글이 조금 많아도 이미 거시 · 시황이면 그대로 두고, 차이가 크면 바꾼다.
        let close = weights(0.50, 0.45);
        assert_eq!(decide(&close, None), Semiconductor);
        assert_eq!(decide(&close, Some(Macro)), Macro);
        assert_eq!(decide(&weights(0.50, 0.35), Some(Macro)), Semiconductor);
        // 직접 고를 수 없는 미분류 · 투자 외는 붙잡지 않는다.
        assert_eq!(decide(&close, Some(Unsorted)), Semiconductor);
        // 같은 글로 다시 판정해도 분류가 흔들리지 않는다.
        let mixed = feed(&["메모리 업황", "금리와 환율", "반도체 장비", "FOMC 정리"]);
        let fresh = judge("노트", &mixed, None);
        assert_eq!(judge("노트", &mixed, Some(fresh)), fresh);
    }

    /// 내려받은 블로그 RSS로 판정을 확인한다. 목록과 RSS는 저장소 밖의 임시 폴더에 둔다.
    /// `FEED_TOPIC_SAMPLES=<폴더> FEED_TOPIC_LIST=<목록.csv> cargo test --lib accuracy -- --ignored --nocapture`
    /// 목록은 `분류,주소,이름` 줄이고, RSS는 `<폴더>/rss/<아이디>.xml`이다.
    #[test]
    #[ignore = "needs blog feeds downloaded into FEED_TOPIC_SAMPLES"]
    fn accuracy_on_downloaded_feeds() {
        let Ok(folder) = std::env::var("FEED_TOPIC_SAMPLES") else {
            return;
        };
        let folder = std::path::Path::new(&folder);
        let list = std::env::var("FEED_TOPIC_LIST").unwrap_or_else(|_| "labels.csv".into());
        let text = std::fs::read_to_string(folder.join(&list)).expect("list");
        let names: HashMap<String, String> = text
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(3, ',');
                let _ = fields.next();
                let address = fields.next()?;
                let name = fields.next().unwrap_or("");
                Some((address.rsplit('/').next()?.to_owned(), name.to_owned()))
            })
            .collect();
        let mut agree = 0;
        let mut labeled = 0;
        println!("| 블로그 | 목록 분류 | 자동 분류 | 일치 | 점수 상위 3 (투자 글 비율) |");
        println!("|---|---|---|---|---|");
        for (_, handle, expected) in
            crate::feeds::extract_listed(&text, crate::feeds::Platform::Naver)
        {
            let Ok(xml) = std::fs::read_to_string(folder.join("rss").join(format!("{handle}.xml")))
            else {
                println!("| {handle} | - | (RSS 없음) | | |");
                continue;
            };
            let Ok(feed) = crate::feeds::parse_naver(&xml) else {
                println!("| {handle} | - | (읽지 못함) | | |");
                continue;
            };
            let weights = weigh(&feed.title, &feed);
            let got = decide(&weights, None);
            let mut ranked: Vec<(Topic, f32)> = Topic::ALL
                .into_iter()
                .zip(weights.scores)
                .filter(|(_, score)| *score > 0.)
                .collect();
            ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
            let top: Vec<String> = ranked
                .iter()
                .take(3)
                .map(|(topic, score)| format!("{} {score:.2}", topic.label(false)))
                .collect();
            let mark = match expected {
                Some(expected) => {
                    labeled += 1;
                    if expected == got {
                        agree += 1;
                        "O"
                    } else {
                        "X"
                    }
                }
                None => "",
            };
            let name = names.get(&handle).map_or(handle.as_str(), String::as_str);
            println!(
                "| {name} | {} | {} | {mark} | {} ({:.2}, 글 {}) |",
                expected.map_or("-", |topic| topic.label(false)),
                got.label(false),
                top.join(", "),
                weights.invest,
                weights.posts
            );
        }
        println!("일치 {agree}/{labeled}");
    }
}
