# Studio 0.6.0 체크포인트

| 작업 | 변경 파일 | 검증 |
| --- | --- | --- |
| 탐색과 컬렉션 | `src/collections.rs`, `src/workspace.rs`, `src/app.rs`, `src/ui.rs` | 기존 컬렉션 JSON을 읽고 문서·종목·리포트를 함께 표시했다. 첨부를 포함한 백업과 실행 중 컬렉션 설정 복원을 확인했다. |
| 본문과 연결 | `src/knowledge_links.rs`, `src/writing.rs`, `src/writing/blocks.rs` | `[[`로 추가한 링크의 클릭, 대상 이름 변경 후 역참조, 블록의 추가·이동·실행 취소, 체크리스트와 표 편집을 검사했다. |
| 리포트 보기 | `src/library/views.rs`, `src/library/view.rs`, `src/library/store.rs` | 기존 검색을 불러오고 보드 변경과 이력을 함께 저장했다. 저장 보기의 조건, 정렬과 화면 구성을 다시 불러왔다. |
| 종목 개요 | `src/company_overview.rs`, `src/research_view.rs` | 선택 종목에 연결된 리포트, 기록, 지표와 일정을 확인했다. |
| 출시 묶음 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, `examples/ui_gallery.rs`, `scripts/package-windows.sh` | Windows x64 교차 빌드, Linux 네이티브 화면, ZIP 무결성, SHA-256을 검사했다. |

기본 테스트 80개와 추가 검사 3개가 통과했다. 서식, Clippy, 0.2.0 작업 공간과 전체 백업 호환성, Windows PE 헤더를 검사했다. 명령과 원시 출력은 [검증 보고서](../workstation/VERIFICATION.md)에 있다. 실행 파일, 전체 소스, 화면, 안내는 클라우드의 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.6.0`에 둔다. 사용 한도 소진에 연동된 재개 예약 식별자는 없다.

다음 항목은 PDF 좌표 강조와 등록 메타데이터 후보, 정규화 재무·다중 가치평가, 판단 스냅샷과 거래 원장, AI 공급자 연결이다. Windows 기기에서 실행, 한국어 IME, DPI, Windows 기본 `curl.exe`도 확인해야 한다. [단계별 구현 보고서](../workstation/PHASES.md)
