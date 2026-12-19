# Studio 0.18.0 일간 리서치 체크포인트

| 단계 | 변경 파일 | 검증 |
| --- | --- | --- |
| UI와 사용 흐름 | `src/intelligence/daily.rs`, `view.rs`, `src/app.rs`, `src/workspace.rs` | 실제 Linux 앱에서 클립보드 가져오기, 미리보기, 전체 저장과 재실행 |
| 입력과 저장 | `src/intelligence/import.rs`, `model.rs`, `store.rs`, `tests/intelligence.rs` | 일반 Markdown, YAML 복수 리서치, BOM·CRLF·코드 블록, 불완전한 메타데이터, 기업·산업 연결, 해시 중복, 18건의 저장·열람·검색 |
| 렌더링 | `src/library/{rich_report,embedded_report,view}.rs`, `assets/rich-report`, `scripts/verify-daily.cjs` | 표 18개, 그래프 2개, 쪽 내 목차, URL 전달, 지원하기 어려운 차트 원본, 읽기 전용 적용 및 기존 렌더러 회귀 검사 |
| 배포 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, `scripts/package-windows.sh`, 사용자 안내 | Windows x64 PE 교차 빌드, DLL 및 내장 자산 확인, 배포 ZIP 검증 |

실제 Windows에서는 ZIP 실행, 가져오기 두 번 클릭, WebView2 열람과 외부 링크 전달을 확인해야 한다. Linux와 Chromium의 검증은 아래에 기록한다. [검증 로그](../../intelligence/verification-0.18.0) · [사용성 계획](../../intelligence/USABILITY_PLAN.md)
