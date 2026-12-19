# Studio 0.10.0 체크포인트

| 작업 | 변경 파일 | 검증 |
| --- | --- | --- |
| 사용자 질문지 | `src/questionnaire_editor.rs`, `src/decision_process.rs` | 유형별 질문과 배점, 순서와 추가·삭제, 기본값 복원, 전체 저장 검증 |
| 생성 시점 보존 | `src/workspace.rs`, `src/app.rs`, `tests/investment_decisions.rs` | SQLite 3의 이전 기록과 수정 이력, 질문지 설정과 새 기록, 전체 백업 |
| 한 화면 평가 | `src/decision_wizard.rs`, `src/decision_list.rs`, `src/ui.rs`, `src/writing.rs` | 단계 이동 없이 문항 답변, 총점과 저장, 목록 검색·필터·보조 도구 |
| 출시 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc` | Windows 교차 빌드, 버전 리소스와 ZIP·SHA-256 확인 |

빌드와 테스트 로그는 [검증 보고서](../workstation/VERIFICATION.md)에 연결합니다. 산출물은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.10.0`에 보관합니다.

실제 Windows 실행과 DPI·한국어 IME는 미검증입니다. 초기 1.0 명세의 정규화 재무, 거래 원장, AI 공급자 연결은 [단계별 구현 기록](../workstation/PHASES.md)에 있습니다.
