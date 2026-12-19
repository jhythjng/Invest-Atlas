# 0.24.0 사용 편의성 및 디자인 작업 체크포인트

기준 소스는 0.23.0 `6763c03`입니다. 런타임 빌드와 최종 재검증은 `8de3203`을 사용했습니다.

| 단계 | 변경 파일 | 검증과 이어갈 항목 |
| --- | --- | --- |
| 검색과 원본 PDF | `src/workspace_actions.rs`, `src/database.rs`, `src/library/view.rs`, `src/ui_audit/` | 개정용 자료 분리. 검색이 연 장문 리포트의 ID, 분석과 PDF를 확인하고 실제 원본 페이지를 렌더했습니다. |
| 읽기 조정 | `src/writing/outline.rs`, `assets/rich-report/report.css`, `report.js` | 네이티브 여섯 크기와 Chromium 22장으로 문단 폭, 확대된 제목 계층과 목차 위치를 확인했습니다. |
| 장문 편집 | `src/library/analysis_note.rs`, `src/library/embedded_report.rs`, `src/ui.rs` | 전체 작업 영역의 편집·분할, 임시 저장, 검색과 비교를 구현했습니다. 초안 복원과 Ctrl+S 버전 저장을 테스트했습니다. |
| 작업 공간과 감사 | `src/research_desk.rs`, `src/research_view.rs`, `src/settings.rs`, `src/ui_audit/` | 빠른 26개 통과. 정밀 최초 119/132, 재실행 13/13 통과. 4K 별도 검증의 툴팁도 재실행했습니다. |
| 배포 | `Cargo.toml`, `assets/app.rc`, `TEST_RESULTS.md`, `MIGRATION.md` | Windows x64 교차 빌드와 배포 ZIP 검증. 실제 Windows와 WebView2 실기기 검증이 남았습니다. |

[테스트 결과](../TEST_RESULTS.md) · [마이그레이션 안내](../../../MIGRATION.md)
