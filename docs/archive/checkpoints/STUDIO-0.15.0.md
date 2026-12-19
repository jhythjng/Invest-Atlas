# Studio 0.15.0 체크포인트

- `src/library/embedded_report.rs`, `src/library/view.rs`, `src/app.rs`에서 eframe 본문에 Wry 자식 뷰를 결합했습니다. Windows는 WebView2, Linux 검증 빌드는 X11의 WebKitGTK를 사용합니다.
- `src/library/rich_report.rs`, `src/library/analysis_note.rs`의 기존 로컬 세션과 SQLite 경로를 재사용했습니다. 리포트 본문과 수정 이력을 기존 구조에 저장하고, 리포트별 읽기 위치를 화면 설정에 추가했습니다.
- `assets/rich-report`에 읽기·원문·분할 모드, 블록 속성, SVG, 접힌 상세, 체크리스트, 목차와 지연 렌더링을 구현했습니다. `scripts/verify-rich-report.cjs`와 `examples/ui_gallery.rs`에서 확인합니다.
- Linux 내장 WebKitGTK와 Chromium으로 앱 내부 열람, 모드, SQLite 연결, 긴 리포트와 A4 출력을 검증했습니다. [검증 결과](../workstation/VERIFICATION.md)
- Windows x64 실행 파일과 WebView2 로더 DLL을 ZIP으로 제공합니다. 실제 Windows 실행, WebView2에서의 PDF 저장과 Windows DPI 검증이 남아 있습니다.
