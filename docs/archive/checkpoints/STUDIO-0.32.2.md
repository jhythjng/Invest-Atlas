# InvestmentAtlas Studio 0.32.2 체크포인트

리포트의 **더보기**와 **분석 도구**가 열리면 내장 WebView의 영역을 숨기던 동작을 재현했습니다. 두 도구는 본문 앞에 공간을 확보해 펼치며 리포트 열람을 유지합니다.

- `src/document_viewer.rs`에서 도구 열기, 접기와 Esc 처리를 공유합니다.
- 글로벌 인텔리전스, 리서치 라이브러리, 텔레그램과 일반 기록의 도구 진입점을 업데이트했습니다.
- `src/library/embedded_report.rs`와 `assets/rich-report/report.js`에서 웹 본문에 포커스가 있을 때의 Esc를 연결했습니다.
- 내장 영역의 겹침 회귀와 네 가지 읽기 진입점의 UI 시나리오를 추가했습니다.

후속 작업은 전 메뉴 UI 감사, Rust 테스트와 Windows 배포 검증입니다.
