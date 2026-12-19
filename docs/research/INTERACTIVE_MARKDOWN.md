# 대화형 투자 리포트 작성

PDF 리포트의 **리포트 보기 → Markdown 붙여넣기**에서 리포트 전체를 붙여넣고 저장합니다. 차트, 다이어그램, 수식과 계산기가 리포트 본문에 표시됩니다. [붙여넣기 예제](interactive-report-example.md)

Windows x64 배포 ZIP에서 `InvestmentAtlas.exe`와 `WebView2Loader.dll`을 같은 폴더에 둡니다. WebView2 Evergreen Runtime이 설치되어 있으면 인터넷 연결 없이 리포트를 열 수 있습니다. [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)

## 사용 방법

- **Markdown 편집**은 원문, **분할 화면**은 원문과 실시간 결과를 표시합니다. 편집 결과는 잠시 뒤 SQLite에 저장됩니다. **버전 기록**에서 저장 시점의 본문을 비교하거나 복원합니다. **원본 PDF**로 첨부 PDF를 엽니다.
- **목차**에서 제목으로 이동합니다. `<details>`와 `<summary>`로 분석 근거를 접고 펼칠 수 있습니다. `- [ ]` 체크리스트의 체크 상태는 Markdown에 반영됩니다.
- 차트의 **데이터 편집**에서 계열이나 데이터셋을 선택하고 값을 입력합니다. 배열과 객체는 JSON으로 편집합니다. **코드 수정**은 선택한 블록만 바꿉니다. 차트의 범례를 누르면 계열을 표시하거나 숨길 수 있고, 축 차트는 하단 슬라이더나 `Ctrl`을 누른 채 스크롤해 확대할 수 있습니다.
- **가져오기**는 UTF-8 `.md` 파일을 불러옵니다. **전체 복사**와 **.md 저장**은 확장 블록을 포함한 원문을 내보냅니다. **이미지**로 PNG, JPEG, GIF, WebP, SVG를 삽입하면 이미지가 원문에 들어갑니다. 이미 추가한 리포트 이미지도 읽습니다.
- 차트의 **PNG** 또는 **SVG**를 눌러 파일을 저장합니다. **PDF 출력**으로 그래프, 수식, 다이어그램과 현재 계산기 결과가 담긴 PDF를 저장합니다.

## ChatGPT에 요청할 때

아래 문장 뒤에 리포트의 목적과 사용할 데이터를 추가하세요. 리포트 전체가 ```` ```markdown ```` 펜스 하나에 감싸여 와도 그대로 붙여넣으면 됩니다. 앱이 바깥 펜스를 벗겨 읽고, 저장된 원문은 바꾸지 않습니다.

> Investment Atlas용 한국어 Markdown 투자 리포트를 작성해 주세요. 일반 Markdown으로 제목, 근거, 표와 위험 범위를 작성하세요. 차트는 별도의 `echarts` 펜스 안에 함수 없는 ECharts JSON 객체를 넣으세요. 산업 구조는 `mermaid` 펜스에 `flowchart LR`로 작성하세요. 수식은 `$…$` 또는 `$$…$$`를 쓰세요. 민감도 분석은 `calculator` 펜스에 단일 JSON 객체를 쓰세요. 리포트 전체를 추가 펜스로 감싸지 마세요.

### ECharts

| 유형 | 설정 |
| --- | --- |
| 선·영역 | `series.type`은 `line`입니다. 영역은 `areaStyle`을 추가합니다. |
| 막대·누적 막대 | `bar`로 설정합니다. 누적할 계열은 같은 `stack` 값을 사용합니다. |
| 원형 | `pie`에 `{ "name": "소재", "value": 40 }` 형식의 데이터를 사용합니다. |
| 복합·이중 Y축 | `series`에 `bar`와 `line` 등 여러 계열을 넣습니다. `yAxis`가 배열이면 두 번째 축에는 `yAxisIndex: 1`을 씁니다. |
| 캔들스틱 | `candlestick`에 `[시가, 종가, 저가, 고가]` 순서로 값을 넣습니다. |
| 산점도·히트맵 | `scatter`는 `[x, y]`를 사용합니다. `heatmap`은 범주형 두 축과 `[x 인덱스, y 인덱스, 값]`을 사용합니다. |
| 워터폴 | 계열 하나를 `waterfall`로 설정합니다. `[이름, 변화]` 또는 `{ "name": "기말", "value": 140, "total": true }` 형식을 사용합니다. `total` 값은 절대 기준을 설정합니다. |

공식 ECharts 옵션의 제목, 툴팁, 범례, 축, 계열, 스타일, 기준선·기준점·구간, 데이터셋·인코딩, 확대·축소, 시각화 매핑, 그래픽, 도구 모음과 애니메이션을 JSON으로 지정할 수 있습니다. 창 크기별 차트 옵션은 `baseOption`과 `media`로 지정합니다. 제목이나 범례가 세로 공간을 크게 차지하면 `grid.top`과 앱의 `height`를 조정하세요. [ECharts 옵션 문서](https://echarts.apache.org/en/option.html) · [예제와 복합 차트](../../tests/fixtures/echarts-compat.json)

`tooltip.formatter`, `axisLabel.formatter`, `label.formatter`에는 각각 `"{b}: {c}억 달러 ({d}%)"`, `"{value}%"`, `"{c}배"`, `"{c}/10"`, `"${c}"`처럼 문자열을 넣을 수 있습니다. `tooltip.valueFormatter`에는 `"{value} °C"`처럼 단위를 붙일 수 있습니다. 데이터셋의 특정 열을 라벨에 표시하려면 `"{@성장률}%"`처럼 차원 이름을 지정하세요. 툴팁은 SVG 리치 텍스트로 표시합니다. 기존 HTML 태그는 일반 텍스트와 줄바꿈으로 변환합니다.

JavaScript 함수 및 콜백, 외부 URL 이미지와 사용자 정의 데이터 변환은 실행 환경에서 차단합니다. 색상과 강조는 JSON 스타일로 설정하고, 데이터 변환에는 `filter`, `sort` 또는 계산한 값을 `dataset.source`에 직접 넣으세요. 적용할 수 없는 디자인 옵션은 **옵션 알림**에 경로를 표시하고 나머지 차트를 렌더링합니다. 알림이 표시되어도 저장된 원문은 그대로 보존됩니다.

### 수식과 계산기

KaTeX의 인라인 표기는 `$…$` 또는 `\(…\)`입니다. 블록에는 `$$…$$`, `\[…\]`, 또는 `latex` 코드 블록을 씁니다. [KaTeX 지원 명령](https://katex.org/docs/supported.html)

`calculator` JSON의 `variables`는 변수 이름과 `value`, `min`, `max`, 선택적 `step`, `label`, `unit`을 지정합니다. `outputs`의 각 항목은 `label`, `expression`, 선택적 `unit`, `digits`를 사용합니다. 변수는 영문, 숫자와 밑줄로 이름을 정합니다. 연산자는 `+`, `-`, `*`, `/`, `%`, `^`이고 괄호를 사용할 수 있습니다. 함수는 `abs`, `sqrt`, `ln`, `log10`, `exp`, `pow`, `min`, `max`, `round`, `floor`, `ceil`입니다. [계산기 JSON 스키마](../../assets/rich-report/calculator.schema.json)

### Mermaid와 이미지

Mermaid의 순서도, 시퀀스 다이어그램, 관계도는 펜스의 본문에 직접 씁니다. 초기화 지시문과 외부 이미지 링크는 이 오프라인 렌더러에서 표시 범위에 포함되지 않습니다. 이미지는 **이미지** 버튼이나 내장 데이터 URI로 삽입합니다.

`svg` 코드 블록에 SVG 문서를 넣을 수 있습니다. 확장 블록은 `echarts id="sales"`, `svg {#map}`, `mermaid{#flow}`처럼 식별자를 지정할 수 있습니다. 예를 들어 `[차트로 이동](#sales)`로 해당 위치를 엽니다.

## 다른 형식으로 쓴 차트와 그래프

AI나 다른 도구가 위 권장 형식과 다르게 쓴 차트도 아래 형식이면 그대로 그립니다. 원문은 바꾸지 않고 화면에서만 바꿔 읽습니다. 바꿔 읽은 차트에는 원래 코드를 펼쳐 볼 수 있는 줄이 붙습니다. [형식별 예제](../../tests/fixtures/markdown-visuals)

| 쓴 형식 | 읽는 방법 |
| --- | --- |
| 펜스 이름 | `echarts` · `echart` · `ECharts`, `chart`, `json`(차트 객체일 때), `chartjs` · `chart.js`, `plotly`, `vega-lite` · `vega`, `apexcharts`, `mermaid` · `mmd`, `math` · `latex` · `tex` · `katex`, `dot` · `graphviz`, `svg`, `html`. 이름 없는 펜스도 차트 JSON이면 차트로 읽습니다. `~~~` 펜스와 네 개 이상의 백틱도 같습니다. |
| 느슨한 JSON | 주석(`//`, `/* */`), 끝의 쉼표, 작은따옴표, 따옴표 없는 키, 둥근 따옴표(“ ”), `NaN` · `Infinity` · `undefined`(빈 값), Python의 `True` · `False` · `None`. |
| 여러 차트 | 한 펜스에 차트 객체를 여러 개 이어 쓰거나 배열 `[{…}, {…}]`로 넣으면 각각 그립니다. |
| JavaScript 예제 | `option = {…}`, `chart.setOption(…)`, `new Chart(ctx, {…})`, `new ApexCharts(el, {…})`, `Plotly.newPlot(…)`, `vegaEmbed(…)`가 든 `js` · `javascript` · `ts` 펜스와 HTML의 `<script>`. 코드는 실행하지 않고 값만 읽으며, 변수로 나눠 쓴 값도 따라가 채웁니다. 함수와 콜백은 빼고 그립니다. |
| Chart.js | 선 · 막대 · 가로 막대 · 누적 · 두 번째 Y축 · 원형 · 도넛 · 레이더 · 극좌표(polarArea) · 산점도 · 거품(bubble). |
| 표 데이터 | `chart` 펜스 안의 CSV · TSV · `;` 구분 값이나 Markdown 표. 첫 열이 항목, 나머지 열이 계열입니다. `chart line`, `chart pie title="비중"`처럼 종류와 제목을 붙입니다. `1,200`, `5%`도 숫자로 읽습니다. |
| YAML | `chart` 펜스에 `type: bar`, `labels: [...]`, `data: [...]`처럼 쓴 설정. |
| Mermaid | `xychart-beta`(가로 `horizontal` 포함)의 `bar` · `line`은 ECharts 차트로 그립니다. `%%{init}%%`와 앞머리 설정은 건너뜁니다. `A[매출 (억원)]`처럼 괄호가 든 이름이 오류를 내면 따옴표를 붙여 다시 그립니다. 사분면 차트도 같습니다. |
| Graphviz | 간단한 `digraph` · `graph`(노드, 화살표, `label`, `rankdir`)는 Mermaid 순서도로 바꿔 그립니다. |
| 수식 | `$$` 없이 쓴 `\begin{equation}`, `align`, `gather`, `cases`, `matrix` 등 블록. |
| SVG · HTML | 본문에 바로 붙인 `<svg>…</svg>`, 차트 스크립트가 든 HTML 조각. 외부 스크립트(`src`)는 불러오지 않습니다. |

Windows에서는 매크로 · 산업 분석글과 종목 분석의 본문 첫머리에 **차트와 함께 읽기**가 나타납니다. 누르면 전체 화면 읽기에서 차트를 그립니다. Windows가 아닌 곳에서는 **차트 포함 브라우저 보기**로 엽니다.

## 차트 크기

ECharts 블록의 최상위 또는 `baseOption`에 `width`, `height`, `aspectRatio`를 지정할 수 있습니다. 가로와 세로는 CSS 픽셀이며 종횡비는 `"16:9"` 또는 숫자입니다. 둘 다 없으면 일반 선 그래프는 960×540, 시계열과 캔들스틱은 1120×630, 막대는 880×660, 원형은 560×560, 산점도는 800×600, 히트맵은 960×720에서 시작합니다. 가로 막대는 항목 수에 맞춰 높이를 늘립니다.

작성자 비율이 있으면 해당 비율을 쓰고, 없으면 입력된 너비·높이 또는 차트 유형의 비율을 사용합니다. 좁은 화면에서는 비율을 유지한 채 축소합니다. 뷰어의 차트별 크기 설정은 Markdown과 별도로 보관합니다.
