# Investment Atlas Studio 1.0 구현 기록

## 0.18.0 · 일간 리서치 사용성

일간 화면, 유연한 입력, 읽기 전용 렌더링과 기존 라이브러리 저장을 연결했습니다. [0.18.0 체크포인트](../checkpoints/STUDIO-0.18.0.md)

## 0.17.0 · 글로벌 투자 인텔리전스

수신·승인, 기업·산업·발굴, 전망·가설 연동, 브리핑·통합 검색의 네 단계로 구현했습니다. 변경 파일과 검증은 체크포인트에 연결합니다. [0.17.0 체크포인트](../checkpoints/STUDIO-0.17.0.md)

## 0.16.0 · ECharts JSON 호환성

- `scripts/update-echarts-options.py`가 ECharts 공식 문서에서 로컬 옵션 카탈로그를 생성합니다.
- `assets/rich-report/chart-compat.js`가 JSON과 문자열 템플릿을 검증하고 항목별 진단을 만듭니다. `report.js`가 내장·브라우저 공통 경로에서 SVG 차트, 반응형 동작과 도구 모음을 연결합니다.
- Node 단위 테스트와 Chromium 테스트를 추가했습니다. [검증 보고서](VERIFICATION.md#0160-echarts-json-호환성)

## 0.15.0 · 앱 내부 대화형 리포트

- `library/embedded_report.rs`, `library/view.rs`에서 리포트 본문에 Wry를 결합하고 모드별 크기, 테마, 스크롤, 내부 링크와 저장을 연결했습니다.
- `assets/rich-report`에서 SVG 블록, 목차와 접힌 상세, 체크리스트, 반응형 레이아웃 및 지연 렌더링을 구현했습니다.

## 0.14.0 · 대화형 투자 리포트

- `library/rich_report.rs`와 로컬 웹 자산으로 ECharts, Mermaid, KaTeX와 계산기를 연결했습니다.
- `library/view.rs`, `library/analysis_note.rs`에서 확장 감지, 분할 편집과 기존 SQLite 본문·버전 저장 경로를 연결했습니다.

## 0.13.0 · Markdown 분석 작성과 관리

- `library/analysis_note.rs`, `library/view.rs`, `ui.rs`에서 붙여넣기와 편집 창, 미리보기, 추가·교체, 본문 복사와 내보내기를 연결했습니다.
- `library/store.rs`, `library/view.rs`에서 분석 본문이 바뀐 저장을 조회하고, 이전 본문을 분석 전용 버전으로 복원하는 흐름을 구현했습니다.

## 0.12.0 · 리포트 요약과 PDF 열기

- `library/view.rs`, `library/surface.rs`, `library/views.rs`, `library/store.rs`에서 PDF 리포트의 기본 보기를 AI 분석 요약으로 바꾸고 원문 버튼을 분리했습니다.
- `ui.rs`, `workspace_tabs.rs`, `writing.rs`에서 상단 탭 막대를 제거하고, 읽기 전용 분할 보기 진입점을 기록 메뉴로 옮겼습니다.

## 0.11.0 · PDF 원문 열람

- `library/view.rs`, `library/surface.rs`, `library/views.rs`에서 PDF 직접 열기, 원문과 목록 전환, 필터·보기 메뉴를 정리했습니다.
- `library/reader.rs`, `ui.rs`에서 폭 맞춤, 본문 검색, 읽기 영역과 선택형 페이지 도구를 구현했습니다.

## 0.10.0 · 질문지 편집과 판단 화면

- `questionnaire_editor.rs`, `decision_process.rs`, `workspace.rs`, `app.rs`에서 질문지 설정 저장과 기록 생성 시점의 질문 보존을 구현했습니다.
- `decision_wizard.rs`, `decision_list.rs`, `ui.rs`, `writing.rs`에서 한 화면 평가, 총점 이동, 간결한 목록과 보조 도구를 연결했습니다.

## 0.9.0 · 투자 의사결정

- `decision_process.rs`, `decision_wizard.rs`에서 종목에 적용하는 매수·매도·보유 질문 30개와 배점, 코멘트, 위험 게이지, 계획을 구현했습니다.
- `decision_list.rs`, `database.rs`, `ui.rs`, `research_view.rs`에서 신규 기록, 유형·종목별 목록, 자동 저장 및 명시적 판단 스냅샷, 기존 형식 호환을 연결했습니다.

## 0.8.0 · 시세와 연구 탐색

- `market_watchlist.rs`, `quotes.rs`, `ui.rs`의 관심 종목과 포트폴리오 표는 선택 종목의 시세와 연구를 연결합니다.
- `company_overview.rs`, `research_view.rs`, `market_history.rs`는 종목 헤더, 전환, 가격·거래량 차트와 별도 연구 흐름을 담당합니다.
- `portfolio_overview.rs`, `tracking.rs`, `market_dashboard.rs`, `research_desk.rs`, `workspace.rs`에서 리뷰 기준 비중, 관심 종목 시세와 검토 대기 접근을 개선했습니다.

## 0.7.0 · 리서치 라이브러리

- `library/surface.rs`와 `library/views.rs`가 검색, 공용 자료 범위, 필터·정렬·보기, 목록·상세 전환을 담당합니다.
- `library/browse.rs`, `library/store.rs`, `library/connections_ui.rs`는 종목 및 주제 탐색·집계, 연결 편집, 공통 근거가 표시되는 관련 리포트를 제공합니다.
- `research_context.rs`, `company_overview.rs`, `research_view.rs`, `ui.rs`는 종목 개요와 산업·매크로 기록에서 해당 라이브러리 범위를 엽니다. 자세한 검증은 [검증 보고서](VERIFICATION.md)에 기록합니다.

## 0.6.0 · 문서와 자료의 연결

- `collections.rs`, `workspace.rs`, `app.rs`, `ui.rs`에서 기존 컬렉션을 문서·종목·리포트를 함께 관리하는 화면으로 확장했습니다. 기존 JSON을 읽고, 백업 복원 후 해당 설정을 다시 적용합니다.
- `knowledge_links.rs`, `writing.rs`, `writing/blocks.rs`에 내부 Markdown 링크와 역참조, 제목·체크리스트·표 블록과 구조 편집을 구현했습니다.
- `library/views.rs`, `library/view.rs`, `library/store.rs`에서 조건과 표현을 보존하는 저장 보기, 분석 상태·유형 보드와 트랜잭션 이동을 추가했습니다.
- `company_overview.rs`, `research_view.rs`에 DB의 현재 자료에서 불러온 종목 개요와 일정을 배치했습니다.
- 스키마 3 호환성, 기존 컬렉션, 초기 저장 보기, 연결 대상 이름 변경, 보드 이동, 복원 후 설정 재저장을 검사합니다. 결과는 [검증 보고서](VERIFICATION.md)에 기록합니다.

## Phase 1 · 작업 공간 개편

- `theme.rs`, `workspace.rs`, `workspace_tabs.rs`, `ui.rs`, `writing.rs`에 Professional Dark·Light, 업무별 탐색, 공용 탭, 창 높이와 폭에 따른 편집 도구, 인스펙터 원문 링크를 구현했습니다. 기존 테마와 탭 설정을 읽습니다.
- `research_desk.rs`, `workspace_actions.rs`, `app.rs`, `market_outlook.rs`에 미처리 자료, 검토 일정, 보유 종목 연결, 최근 리뷰 비교, 이전 시장 평가를 연결했습니다. 기록 모듈은 두 열이나 한 열로 표시할 수 있으며 기존 순서와 숨김 설정을 사용합니다.
- `research_view.rs`에서 종목 개요와 최근 판단 근거를 정리하고 종목을 유지한 채 기록을 시작할 수 있도록 연결했습니다.
- 기본 회귀 테스트와 Windows 교차 빌드가 통과했습니다. 30개 해상도·배율 조합에서 일기 편집과 인스펙터 표시를 확인했습니다.
- 기록 모듈 제목을 드래그하면 순서를 저장합니다. 좁은 창에서는 **보기** 메뉴에서 인스펙터를 별도 창으로 엽니다. 상세 보유 위험 조건과 모든 대시보드 모듈의 개별 폭·높이 지정은 후속 범위입니다.

## Phase 2 · 적용된 부분

- `library/view.rs`, `library/reader.rs`, `library/annotations.rs`, `library/store.rs`, `library/annotations.sql`에 PDF 추출 작업 분리, 대기 등록 취소, 페이지 메모·북마크·텍스트 강조를 구현했습니다. `workspace_actions.rs`의 검색 결과를 원문 페이지에 연결했습니다.
- 0.6.0에서 위키 링크 입력과 일반 문서 간 역참조를 추가했습니다. 영역 좌표 위에 직접 하이라이트를 그리는 기능과 가져오기 시 제목·기관·일자의 자동 후보는 남아 있습니다.
- `tests/research_library.rs`에서 초기 스키마 2와 그 백업을 이전하고 원본 PDF, 버전 이력, 주석을 포함한 새 백업을 확인했습니다.
- 실제 PDF 두 페이지 렌더링, 100개 파일 등록 및 중복 검사, 새 작업 공간에서 주석 복원이 통과했습니다.

## Phase 3–5 · 후속 범위

종목별 정규화 재무 모델과 다중 가치평가, 의사결정 스냅샷과 고정소수점 거래 원장, 실제 AI 공급자 연결, 목표 데이터 규모 성능 및 실제 Windows 테스트가 남아 있습니다. 기존 리뷰·PER·시나리오·비중 관리·AI 복사 및 붙여넣기는 계속 이용할 수 있습니다.

현재 빌드는 0.15.0입니다. 테스트 결과와 확인 범위는 [검증 보고서](VERIFICATION.md)를 참조하세요.
