# Studio 0.14.0 체크포인트

- `src/library/rich_report.rs`, `src/library/view.rs`, `src/library/analysis_note.rs`, `src/library/surface.rs`에서 보고서별 로컬 세션, 확장 감지, 브라우저 실행과 SQLite 저장·이력을 연결했습니다.
- `assets/rich-report`에 ECharts·Mermaid·KaTeX와 Markdown 렌더러를 포함하고 HTML 편집기, 두 JSON 스키마 및 계산기 수식 해석기를 구현했습니다. `build.rs`에서 자산을 실행 파일에 포함합니다.
- `scripts/verify-rich-report.cjs`, `examples/verify_rich_report.rs`와 Rust 테스트로 검증했습니다. 기본 자동 테스트 106개와 0.2.0 백업 복원이 통과했습니다. Chromium에서 모든 차트 유형과 A4 PDF를 확인했습니다. [검증 로그](../workstation/verification-0.14.0)
- 실행 파일과 전체 소스는 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.14.0`에 보관합니다. 실제 Windows 실행, 기본 브라우저 연동과 인쇄 창 검증이 남아 있습니다.
