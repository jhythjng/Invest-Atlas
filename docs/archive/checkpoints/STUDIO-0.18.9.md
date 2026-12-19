# Studio 0.18.9 목차 체크포인트

| 단계 | 변경 파일 | 검증 결과 |
| --- | --- | --- |
| 네이티브 읽기 | `src/writing.rs`, `src/writing/outline.rs`, `src/telegram/view.rs`, `src/intelligence/daily.rs` | 단위 테스트에서 Markdown 제목, 코드 블록, 같은 제목과 참조 링크를 확인했습니다. Linux 앱에서 넓고 좁은 창의 목차 이동과 원문 보존을 확인했습니다. |
| 글로벌 인텔리전스 웹 리포트 | `assets/rich-report/{index.html,report.js,report.css}`, `scripts/verify-daily.cjs` | Chromium에서 3가지 창 너비로 열고 목차 표시, 접기와 제목 이동을 확인했습니다. 기존 장문 리포트·표·차트 테스트가 통과했습니다. |
| 릴리스 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, 사용자 매뉴얼 및 릴리스 문서 | 테스트와 Windows 빌드 결과는 검증 보고서에 기록합니다. |

남은 검증은 실제 Windows에서 저장된 텔레그램과 글로벌 인텔리전스 문서를 열어 넓고 좁은 창의 목차를 확인하는 것입니다. [검증 로그](../../intelligence/verification-0.18.9)
