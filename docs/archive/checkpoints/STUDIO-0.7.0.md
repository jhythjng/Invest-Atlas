# Studio 0.7.0 체크포인트

| 작업 | 변경 파일 | 확인 |
| --- | --- | --- |
| 라이브러리 목록과 탐색 | `src/library/surface.rs`, `src/library/browse.rs`, `src/library/view.rs`, `src/library/views.rs`, `src/workspace.rs` | 검색과 저장 보기 분리, 목록·상세 전환, 주제 검색 및 화면 이동 시 열린 리포트 탭 유지 |
| 분야 연결과 집계 | `src/library/store.rs`, `src/library/connections_ui.rs` | 산업 계층, 정확한 매크로 주제, 복수 연결의 상위 집계 중복 제거, 연결 근거와 기존 기업명 보존 |
| 종목·기록에서 접근 | `src/research_context.rs`, `src/company_overview.rs`, `src/research_view.rs`, `src/ui.rs` | 종목 직접 연결·관련 산업·관련 매크로 그룹, 같은 리포트의 중복 제거 |
| 검증과 화면 | `tests/research_library.rs`, `examples/ui_gallery.rs`, `Cargo.toml`, `assets/app.rc`, `docs/workstation/screens-0.7.0/` | Linux 기본 테스트 86개 통과, 실패 0개, 기본 제외 4개. 화면·마이그레이션·빌드 결과는 아래 보고서에 기록 |

검증 명령과 로그는 [검증 보고서](../workstation/VERIFICATION.md)에 있습니다. Windows 실행 파일과 전체 묶음은 클라우드의 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.7.0`에 보관합니다.

다음 검증은 실제 Windows에서 실행, DPI 및 한국어 IME입니다. 원래 명세에서 남아 있는 PDF 영역 강조, 정규화 재무 모델과 가치평가, 거래 원장, AI 공급자 연결은 [단계별 구현 보고서](../workstation/PHASES.md)에 이어집니다.
