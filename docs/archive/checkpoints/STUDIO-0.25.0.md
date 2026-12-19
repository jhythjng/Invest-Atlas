# Studio 0.25.0 작업 체크포인트

## 1. 시각화 레이아웃

- 기준 버전은 0.24.0 커밋 `9eb69da`다.
- `assets/rich-report`의 공통 차트 크기 정책, 수치 및 비율 검증, 차트별 조작 및 표의 내용 기반 너비를 개발 중이다.
- `node --check assets/rich-report/report.js` 통과.
- 다음 작업은 차트 크기 저장, 읽기 설정과의 연동, 반응형 실측을 포함한다.

## 2. 읽기 설정과 작업 공간

- `src/document_viewer.rs`, `src/library/rich_report.rs`, `src/library/embedded_report.rs`에서 읽기 설정과 차트별 배율·비율의 로컬 저장을 연결했다.
- `src/library`, `src/intelligence`, `src/telegram`, `src/workspace.rs`에서 리포트 세션과 미리보기 정책을 연결했다.
- `src/writing/report_list.rs`, `src/market_watchlist.rs`, `src/ui.rs`, `src/research_desk.rs`, `src/settings.rs`에서 목록 너비, 종목 미리보기, 설정과 카드 레이아웃을 조정했다.
- 초기 변경 빌드의 Rust 137개 테스트와 ECharts 검증 14개 통과. 최종 소스로 다시 빌드하고 있다.

## 3. 실측 및 감사

- `tests/fixtures/visual-reader.md`와 `scripts/audit-visual-reader.cjs`로 0.24.0과 0.25.0을 동일 리포트에서 검증했다. 측정 결과와 비교 캡처는 배포의 UI Audit ZIP에 포함한다.
- 첫 표준 Linux 감사에서는 120개 중 119개 통과. 라이브러리 툴팁 시간 초과 한 건을 발견했고 egui의 최근 클릭 뒤 호버 억제 조건을 반영했다. 최종 감사에서 툴팁과 목차 하단 접근을 다시 확인한다.
- Windows x64 재빌드, 최종 Rust/Chromium 회귀 검사, 데이터 복사본 검증, 아카이브 검증이 남아 있다. 이 환경에는 실제 Windows가 없다.


## 4. 최종 검증과 배포

- 잠금 파일을 사용한 Rust 전체 테스트 137개, Node 차트 호환 테스트 14개, rustfmt 및 Clippy 통과. 목차 감사 조정 뒤 감사 유닛 테스트 3개를 다시 실행했다.
- Chromium에서 기존 전체 리포트 회귀, 여섯 뷰포트 실측, 다섯 글자 크기, 분할 화면의 너비 조정과 스크롤 연동, 저장과 다시 열기, A4 PDF를 확인했다.
- 표준 네이티브 감사에서 21개 메뉴를 다뤘다. 4K 대상 보완 감사 8개 통과. 1440×900 툴팁 재실행 통과. 1440×900 목차 자동 클릭의 시간 초과와 별도의 실제 포인터 이벤트로 14번째 절에 도달한 캡처를 함께 보관했다.
- 최종 Windows x64 교차 빌드 및 데이터 호환성 확인. 실제 Windows/WebView2 실행, 장치 DPI와 Windows PDF 출력은 후속 검증 항목이다.
