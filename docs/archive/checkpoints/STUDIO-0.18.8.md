# Studio 0.18.8 텔레그램 체크포인트

| 단계 | 변경 파일 | 실행한 검증과 결과 |
| --- | --- | --- |
| 탐색 메뉴 | `src/{app,ui,workspace,workspace_actions,collections}.rs`, `src/library/view.rs` | Linux 앱에서 수집함과 연구 컬렉션 메뉴가 사라지고 텔레그램으로 이동하는 것을 확인했습니다. |
| 저장·업데이트 | `src/database.rs`, `src/telegram/store.rs`, `tests/research_library.rs` | 스키마 5 업데이트, 이전 연구 노트와 수정 이력 보존, 60건 이상을 대상으로 전체 삭제 및 복구, 전체 백업 복원을 테스트했습니다. 스키마 2 테스트의 기존 DB 모형에서도 새 테이블을 제외했습니다. |
| 가져오기·열람·삭제 | `src/telegram/{mod,view}.rs`, `src/{lib,writing,deletion}.rs`, `src/writing/clipboard.rs`, `src/intelligence/daily.rs` | Linux에서 세 방식으로 붙여넣고 메타데이터를 확인했습니다. 개별·전체 삭제 후 취소, 원문을 그대로 보관하는지 검증했습니다. |
| 릴리스 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, `README.md`, `MIGRATION.md`, `CHANGELOG.md`, `ARCHITECTURE.md`, `DESIGN_REVIEW.md`, `TEST_RESULTS.md`, `docs/workstation/{MANUAL,VERIFICATION}.md` | Windows x64 빌드와 테스트 결과는 검증 보고서에 기록합니다. |

남은 항목은 실제 Windows에서 붙여넣기, 목록 및 전체 삭제를 확인하는 것입니다. [검증 로그](../../intelligence/verification-0.18.8)
