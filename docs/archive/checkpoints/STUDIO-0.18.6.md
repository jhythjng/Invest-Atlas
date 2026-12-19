# Studio 0.18.6 삭제 버튼 체크포인트

| 단계 | 변경 파일 | 실행한 검증과 결과 |
| --- | --- | --- |
| 개별과 여러 건 삭제 | `src/deletion.rs`, `src/ui.rs`, `src/library/{surface,view,views,annotations}.rs`, `src/{collections,market_outlook,questionnaire_editor,tracking}.rs`, `src/writing/blocks.rs`, `src/intelligence/view.rs` | Linux 앱에서 두 건을 선택해도 개별 **×**는 한 건만 삭제하는지 확인했다. 상단 **선택 삭제**, 확인 창과 삭제 취소도 확인했다. |
| 차트 편집 | `assets/rich-report/report.js`, `scripts/verify-rich-report.cjs` | 차트 행 추가·개별 삭제 및 저장을 Chromium에서 확인했다. |
| 응용 화면과 릴리스 | `tests/workspace.rs`, 버전 리소스와 도움말 | 테스트 로그와 Windows x64 교차 빌드 기록을 남긴다. |

다음 환경에서 실제 Windows 구동을 검증할 수 있다. [로그](../../intelligence/verification-0.18.6)
