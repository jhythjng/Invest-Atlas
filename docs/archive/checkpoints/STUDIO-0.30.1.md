# Investment Atlas Studio 0.30.1 체크포인트

0.30.0의 게시물 흐름을 정리했습니다. SQLite 스키마와 백업 형식은 기존 8을 사용합니다.

| 작업 | 변경 및 검증 |
| --- | --- |
| 등록과 일기 편집 | `theme.rs`, `ui.rs`, `workspace.rs`, `writing.rs`, `import_material.rs`. 제목 클릭부터 편집기까지 연결하고 검색·종목 문맥을 유지했습니다. 기존 자동 저장과 버전 기록을 사용합니다. |
| 리포트와 삭제 | `document_viewer.rs`, `deletion.rs`, `decision_list.rs`, `library`, `telegram`, `intelligence`. 읽기에서 바로 편집하거나 삭제 확인을 열 수 있고, 목록의 삭제 접근성 이름에 제목을 포함합니다. |
| 검증 | `tests/workspace.rs`, `ui_audit/{capture,plan}.rs`. 기존 통합 테스트 18/18에서 일기 목록의 직접 편집, 행 삭제 확인, 취소, 삭제 이전 본문 저장, 삭제 취소를 검증했습니다. 최종 Linux 네이티브 감사 27/27 및 142단계 통과. Rust 157개, 포맷 및 Clippy 검증 통과. |

Windows용 배포는 x64 교차 빌드입니다. 후속 확인은 실제 Windows 실행과 내장 WebView2입니다. 상세 결과는 [테스트 기록](../TEST_RESULTS.md)에서 확인합니다.
