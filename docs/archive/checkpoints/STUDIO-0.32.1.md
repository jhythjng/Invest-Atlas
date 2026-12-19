# InvestmentAtlas Studio 0.32.1 체크포인트

기존 읽기 설정 창은 Windows 자식 WebView 위에 겹쳐 표시됐습니다. 이전 버전은 겹침을 막기 위해 설정이 열린 동안 WebView를 숨겨 본문이 사라졌습니다.

- `document_viewer.rs`와 `ui.rs`에서 화면 하단을 설정용으로 먼저 확보하고 남은 영역에 본문을 표시합니다. 본문 폭을 유지하면서 설정과 문서를 동시에 사용합니다.
- `library/embedded_report.rs`와 `assets/rich-report/report.js`에서 내장 본문이 키보드 포커스를 가진 경우 Esc로 읽기 설정을 먼저 닫을 수 있게 했습니다.
- `ui_audit`와 프리미엄 리더 브라우저 감사에 본문과 설정 동시 표시, 설정 저장, 닫기와 키보드 회귀를 추가했습니다.

릴리스 소스 커밋은 `bf30415a3a10bb12bc2dcd123501e19626b99f28`입니다. Linux UI 감사 59건과 Rust 테스트 164건을 통과했습니다. Chromium에서 본문 높이를 줄인 상태로 읽기 위치와 Esc 처리를 검증했습니다. [검증 결과](../TEST_RESULTS.md)

Windows x64 실행 패키지와 화면 증거는 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.32.1/`에 있습니다. 실제 Windows 실행과 WebView2 동작은 기기에서 추가 검증해야 합니다.
