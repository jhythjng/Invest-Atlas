# Studio 0.18.2 붙여넣기 체크포인트

| 단계 | 변경 파일 | 실행한 검증과 결과 |
| --- | --- | --- |
| 목록·열람의 Ctrl+V | `src/intelligence/{daily,view}.rs` | 단위·통합 테스트, Clippy, 포맷 검사 통과. Linux에서 한글·차트 원문 보존 및 저장, 검색어 입력과 미리보기 보호 확인. |
| 내장 웹뷰에서 단축키 전달 | `assets/rich-report/report.js`, `src/library/{embedded_report,view}.rs`, `scripts/verify-daily.cjs` | Chromium에서 신뢰된 키 입력, 내부 검색과 스크립트 이벤트 제외, 기존 차트·리포트 회귀 검사 통과. |
| 릴리스 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, 릴리스 문서 | Windows x64 교차 빌드, PE 버전·WebView2 로더·내장 스크립트 확인. |

다음 확인 항목은 실제 Windows에서 앱의 목록과 WebView2 본문에 포커스가 있을 때 Ctrl+V로 미리보기와 저장이 동작하는지 검증하는 일이다. [검증 로그](../../intelligence/verification-0.18.2)
