# InvestmentAtlas Research Format v1

기본 출력은 일반 Markdown이다. 글로벌 인텔리전스에 붙여넣으면 여러 제목이나 `END_REPORT` 줄이 있어도 원문마다 한 건으로 저장한다. `---` 사이의 YAML은 선택 사항이다. 인식할 수 없는 메타데이터는 원문에 보존하고 읽을 수 있는 본문은 계속 가져온다. 아래 JSON 규격과 기존 `--- atlas` 형식도 읽는다. [일간 예제](daily-example.md)

리포트는 UTF-8로 입력한다. **AI 리서치 수신함**은 원본을 먼저 보관하고, 승인한 항목은 글로벌 인텔리전스에 표시한다. [가져오기 예제](example.json)

## 입력 방식

| 형식 | 구조 |
| --- | --- |
| JSON 배치 | `{"schema_version":1,"batch_id":"…","reports":[{…}]}` |
| JSON 한 건 | 리포트 객체 하나. 한 건 또는 배열도 읽는다. 생략한 스키마 버전은 1이다. |
| 구조화 Markdown | 첫 줄 `--- atlas`, 다음 줄부터 JSON 객체, 닫는 `---` 다음부터 Markdown 원문 |
| 일반 Markdown·TXT | 본문 그대로 보관한다. 첫 번째 H1 또는 첫 문장에서 제목을 제안한다. |
| 기존 Markdown 구분자 | `<!-- atlas:next -->`는 연구 도구 **승인 대기 자료**의 기존 파일 가져오기에서 보고서를 구분한다. 기본 글로벌 인텔리전스에서 붙여넣은 내용은 한 건으로 저장한다. |
| PDF | 승인 대기 리포트 상세에서 PDF를 고른 뒤 승인한다. 저장된 리포트에서 PDF 사본을 저장할 수 있다. |

한 입력에 최대 200건, 여러 파일을 함께 수신할 때 텍스트 합계 최대 12 MiB를 처리한다. 최상위 JSON을 감싼 하나의 `json` 코드 펜스를 붙여넣어도 된다. 파일 가져오기에서 파싱이 실패하면 원문과 오류를 수신함에 남긴다. 승인 전에 초안을 수정할 수 있다.

## 가져온 차트

표준 `echarts` JSON이 기본 형식이다. `chartjs`, `plotly`, `vega-lite`와 이름 없는 JSON 코드 펜스에서 형식을 인식할 수도 있다. 별도의 한 줄에 백틱으로 감싼 JSON도 가져온 문서에서 인식한다. 바로 앞의 `제목:`과 `단위:`는 차트 표시에 사용한다. Plotly는 기본 선·막대·원형·산점도, Vega-Lite는 데이터가 블록 안에 들어 있는 기본 선·막대·영역·산점도를 지원한다.

`const option = {...}`처럼 값이 직접 들어 있는 예제는 읽기 화면에서 데이터만 추출한다. 차트의 JavaScript 함수 또는 외부 참조는 실행하지 않는다. 적용하기 어려운 블록에서도 Markdown 원문은 유지한다. [차트 예제](../../tests/fixtures/ai-daily-research.md)

## 리포트 객체

| 항목 | 필드 |
| --- | --- |
| 식별 | `report_id`, `title`, `kind`. 반복 입력에서 같은 리포트에는 같은 ID를 사용하고 새로운 출처·판본에는 새 ID를 사용한다. |
| 날짜 | `occurred_at`, `published_at`, `analyzed_at`, `event_date`는 `YYYY-MM-DD`. 수신 시각은 앱이 기록한다. |
| 분류 | `provider`, `regions[]`, `industries[]`, `companies[]`, `keywords[]`. 산업은 `대/중/소` 경로로 최대 3단계다. |
| 평가 | `importance`, `confidence`, `relevance`는 각각 0~100 또는 생략. `importance_reason`, `impact`, `horizon`에 근거와 방향, 기간을 적는다. |
| 사건 | `event_type`, `event_id`, `event_title`, `event_date`. 동일 사건의 다른 출처에는 공통 `event_id`와 고유 `report_id`를 쓴다. |
| 전망 | `previous_outlook`, `revised_outlook`, `change_reason`, `figures[]`. |
| 검토 | `facts[]`, `risks[]`, `implications[]`, `checks[]`, `sources[]`. |
| 연결 | `theses[]`, `relations[]`, `discovery[]`. |
| 본문 | `body`의 Markdown 줄바꿈을 유지한다. 차트·수식·Mermaid 등의 코드 펜스를 그대로 넣는다. `charts[]`에 ECharts JSON 옵션 객체를 넣으면 본문 뒤에 별도 ECharts 코드 블록을 생성한다. |

제목이나 제목을 도출할 본문을 제공한다. 날짜·점수·분류가 확인되지 않으면 생략한다. `markdown`·`analysis`는 `body`의 별칭이다. 기존 리포트 스타일의 `report_type`, `published_date`, 문자열 기업명 배열도 인식한다.

### 배열 원소

- `companies[]`는 `name`, `exchange`, `ticker`, `legal_id`, `region`, `aliases[]`, `industries[]`, `tier`, `exposure`를 쓴다. 기업명에 더해 거래소·종목코드 또는 법인 식별자를 제공하면 동명 기업이 구분된다. `exposure`에 `direct` 또는 `indirect`를 표기한다. AI의 `tier`는 제안으로 원문에 남으며, 보유와 관심 분류는 현재 사용자의 종목 등록 상태를 따른다.
- `facts[]`는 `kind`, `text`, `source`다. 유형은 확정 사실, 기업 주장, 시장 전망, 애널리스트 의견, AI 추론, 미확인 루머 중에서 선택한다. `sources[]`는 `title`, `url`, `page`, `published_at`다.
- `figures[]`는 `company` 객체 또는 `industry` 경로, `metric`, `period`, `as_of`, `currency`, `unit`, `basis`, `kind`, `origin`, `source`, 숫자 `value`를 쓴다. `kind`는 `actual` 또는 `estimate`. `origin`에는 시장 컨센서스, 증권사명, AI, 사용자 등 추정 주체를 넣는다. 단위와 회계 기준이 같은 동일 기간 전망을 비교하며 출처와 기준이 없으면 검증 대상으로 표시한다.
- `theses[]`는 기존 가설의 `id` 또는 정확한 `title`, `assessment`, `evidence`, `counter_evidence`, `confidence`, `figures[]`, `checks[]`, `valid_until`을 쓴다. 가설 평가 문자열은 가설 강화, 가설 약화, 가설 반박, 새로운 가설, 변화 없음, 판단 보류 중에서 선택한다.
- `relations[]`는 `subject`와 `object` 기업 객체, `kind`, `note`를 쓴다. 방향을 구분하고 경쟁사·고객사·공급사·협력사·모회사·자회사·지분 투자·산업 생태계·대체 기술·원자재·장비 공급망 중 하나를 사용한다.
- `discovery[]`는 `company` 객체에 `criteria[]`, `reason`, `idea`, `business`, `overlooked`, `earnings`, `valuation`, `edge`, `catalysts[]`, `failure[]`, `checks[]`, `sources[]`를 추가한다. 후보 등록과 매수 판단은 각각 사용자 조작을 따른다.

정확히 같은 수신 원본은 한 번 보관한다. 승인에서 본문 해시와 리포트 ID를 비교한다. 사건 그룹과 모순 수치는 여러 출처를 보존하므로 서로 다른 출처를 같은 ID로 재사용하지 않는다. [기존 대화형 리포트 형식](../research/INTERACTIVE_MARKDOWN.md)
