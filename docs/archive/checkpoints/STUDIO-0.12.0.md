# Studio 0.12.0 체크포인트

- `src/ui.rs`, `src/workspace_tabs.rs`, `src/writing.rs`에서 상단 **열린 작업** 막대를 제거하고 분할 읽기 메뉴를 기록 화면으로 옮겼습니다.
- `src/library/view.rs`, `src/library/surface.rs`, `src/library/store.rs`, `src/library/views.rs`에서 PDF 리포트의 요약 기본 보기와 직접 원문 열기를 연결했습니다. SQLite 스키마는 3입니다.
- `tests/research_library.rs`, `examples/ui_gallery.rs`에서 기본 요약, 원문 버튼, 열람 위치, 인용 쪽 이동 및 네이티브 화면을 확인했습니다. 자동 테스트 104개와 원본 0.2.0 백업 복원 검사가 통과했습니다. [검증 보고서](../workstation/VERIFICATION.md)
- Windows x64 실행 파일과 전체 소스는 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.12.0`에 보관합니다. 실제 Windows 실행, 고해상도 배율 및 한국어 IME 확인이 남아 있습니다.
