# Studio 0.9.0 체크포인트

| 작업 | 변경 파일 | 검증 |
| --- | --- | --- |
| 질문과 저장 모델 | `src/decision_process.rs`, `src/domain.rs` | 세 경로의 질문 30개, 경로별 100점, 미평가와 0점, 기존 JSON·Markdown |
| 평가 및 읽기 | `src/decision_wizard.rs`, `src/ui.rs`, `src/writing.rs`, `src/workspace.rs` | 질문별 점수·코멘트와 총점 게이지, 세 행동 전환, 계획과 스냅샷, 읽기·이력 |
| 목록과 종목 진입 | `src/decision_list.rs`, `src/app.rs`, `src/database.rs`, `src/research_view.rs`, `src/workspace_actions.rs` | 유형·종목 필터, 페이지 이동, 기존 형식과 새 형식, 해당 종목에서 기록 시작 |
| 호환성과 출시 | `tests/investment_decisions.rs`, `examples/ui_gallery.rs`, `Cargo.toml`, `assets/app.rc` | 기본 테스트 99개, SQLite 3 전체 백업 복원, 종목별 질문과 스냅샷 Linux 캡처, Windows 교차 빌드 |

실행 파일, 전체 소스 및 화면은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.9.0`에 있습니다. 명령 출력과 검증 세부 사항은 [검증 보고서](../workstation/VERIFICATION.md)에 있습니다.

실제 Windows 실행과 DPI·한국어 IME를 추가로 확인해야 합니다. 초기 1.0 명세의 정규화 재무 모델과 다중 가치평가, 거래 원장, AI 공급자 연결은 [단계별 구현 보고서](../workstation/PHASES.md)에 기록했습니다.
