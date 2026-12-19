# InvestmentAtlas Studio 0.31.1 체크포인트

읽기 설정이 리포트 본문에 가려져 항목을 조작할 수 없다는 제보를 확인했습니다. egui 0.31의 읽기 메뉴는 별도 상태를 사용하며 Windows 내장 WebView는 부모 화면 위에 별도 자식 창으로 합성됩니다.

- `document_viewer.rs`에 스크롤 가능한 읽기 설정 대화상자를 두고 읽기·편집 진입점의 공통 설정을 연결했습니다.
- `library/embedded_report.rs`의 공통 호스트에서 현재 프레임에 그린 읽기 메뉴와 대화상자를 감지해 본문을 잠시 숨깁니다. 읽기·편집·전체 화면에 전달되는 Escape를 분리했습니다.
- `ui_audit`에 읽기·분할 화면·PDF·전체 화면에서 설정을 바꾸고 저장과 복귀를 확인하는 시나리오를 추가했습니다.
- 작은 창에서 긴 더보기 메뉴를 스크롤할 수 있게 했습니다. 전체 화면 복귀 회귀에서 목차 선택이 어긋나는 경우를 확인해 `writing/outline.rs`의 읽던 위치 계산을 보완했습니다.

최종 릴리스 커밋 `5f1f0892fc7340edeaeca4b21f0ca9b1c5abb7e2`로 Windows x64 ZIP을 빌드·추출 검증했습니다. Rust 테스트 163건과 포맷·Clippy를 통과했습니다. [검증 결과](../TEST_RESULTS.md)

Linux UI 감사에서 읽기 설정 27건, 기존 읽기 도구와 위치 복원 7건, 빠른 감사 26건을 통과했습니다. 배포본과 검증 자료는 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.31.1/`에 있습니다.

실제 Windows 실행과 WebView2 렌더링은 Windows 기기에서 검증해야 합니다.
