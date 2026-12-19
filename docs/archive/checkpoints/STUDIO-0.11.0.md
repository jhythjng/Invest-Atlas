# Studio 0.11.0 체크포인트

- `src/library/view.rs`, `src/library/surface.rs`, `src/library/views.rs`, `src/workspace_tabs.rs`에서 PDF 직접 열기, 열린 탭의 보기 복원, 목록·필터·정렬을 연결했습니다.
- `src/library/reader.rs`, `src/ui.rs`에서 넓은 원문 표시, 본문 검색, 선택형 페이지 도구와 좁은 창의 배치를 구현했습니다.
- `tests/research_library.rs`, `examples/ui_gallery.rs`로 PDF 열기, 인용 쪽, 검색, 네이티브 화면을 검사했습니다. 자동 테스트 104개 통과 및 Windows x64 교차 빌드를 확인했습니다. [검증 보고서](../workstation/VERIFICATION.md)
- 산출물은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.11.0`에 보관합니다. 실제 Windows 실행과 DPI·IME 검증은 남아 있습니다.
