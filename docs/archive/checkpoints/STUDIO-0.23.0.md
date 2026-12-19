# 0.23.0 Markdown Premium Reader 작업 체크포인트

기준은 0.22.0 소스 `bc0920f`입니다. 검증한 런타임 커밋은 `1944da9ff56d064fb08d7b70c9ba909536c8b1a8`입니다.

| 단계 | 변경 파일 | 검증과 이어갈 항목 |
| --- | --- | --- |
| 집중 읽기 및 목록 복귀 | `src/document_viewer.rs`, `src/ui.rs`, `src/workspace.rs`, Telegram, Global Intelligence, Library | 공통 도구 모음, 현재 창 읽기, 목록 복귀. 실제 목록을 클릭해 읽기 상태를 검증했습니다. |
| 네이티브 및 HTML 본문 | `src/writing/`, `assets/rich-report/`, `src/library/embedded_report.rs`, `build.rs` | 글꼴, 목차, 본문 폭, 차트·수식·표 및 PDF를 검증했습니다. Windows에서 네이티브 창과 WebView2 메시지·인쇄 대화상자를 확인하는 검증이 남았습니다. |
| 자동화 | `src/ui_audit/`, `tests/fixtures/premium-reader.md`, `scripts/audit-premium-reader.cjs`, `scripts/verify-rich-report.cjs` | UI Audit 109/110 통과. 라이브러리 목록 버튼 툴팁은 전체 실행에서 시간 초과가 발생했고 같은 시나리오 단독 실행에서 통과했습니다. Chromium 읽기 캡처 23개와 리포트 회귀 통과. |
| 배포 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, `CHANGELOG.md`, `MIGRATION.md`, `DESIGN_REVIEW.md` | Rust 135개, ECharts 14개, 형식 검사와 Clippy 통과. Windows x64 실행 파일과 검토 ZIP을 생성했습니다. |

[테스트 결과](../TEST_RESULTS.md) · [마이그레이션 안내](../../../MIGRATION.md)
