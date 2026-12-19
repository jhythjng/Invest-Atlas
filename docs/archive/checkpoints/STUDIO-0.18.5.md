# Studio 0.18.5 리포트 분리와 관리 체크포인트

| 작업 | 변경 파일 | 검증 |
| --- | --- | --- |
| 두 목록 저장·조회 분리 | `src/database.rs`, `src/intelligence/{store,view,daily,separate.sql}`, `src/knowledge_links.rs` | 스키마 4 업그레이드, 인텔리전스 전용 저장, 개별 수정·삭제와 PDF 백업 복원 테스트. |
| 라이브러리 삭제 | `src/deletion.rs`, `src/library/{surface,view,views}.rs` | Linux 앱에서 개별 및 선택 삭제·취소, 두 목록의 독립성, SQLite 무결성 확인. |
| 릴리스 | 버전 리소스와 패키지 | Windows x64 교차 빌드와 ZIP 검증. |

다음 실행 환경에서는 실제 Windows 실행과 WebView2 화면을 검증할 수 있다. [검증 로그](../../intelligence/verification-0.18.5)
