# Studio 0.18.7 글로벌 인텔리전스 체크포인트

| 단계 | 변경 파일 | 실행한 검증과 결과 |
| --- | --- | --- |
| 원문 단위 저장과 목록 | `src/intelligence/{import,store,daily,view}.rs` | Rust 단위 테스트에서 붙여넣기 한 건당 저장 한 건, 원문 일치와 기존 복수 레코드 그룹화를 확인했습니다. 인텔리전스 통합 테스트 8개도 통과했습니다. |
| 최신 날짜별 요약 | `src/intelligence/{briefing,mod,daily}.rs` | Linux 앱에서 두 날짜를 저장하고 재실행했습니다. 최신 날짜의 네 분야 요약, 문서별 목록, 좁은 창 재배치와 본문 열기를 확인했습니다. 단위 테스트에서 최신 문서 삭제 후 대시보드의 기준일도 확인했습니다. |
| 장문 리포트 | `examples/verify_rich_report.rs`, `scripts/verify-daily.cjs` | 오프라인 Chromium에서 한 문서의 제목 섹션 18개, 표 18개와 차트 8개를 확인했습니다. ECharts 호환성 테스트 14개가 통과했습니다. |
| 릴리스 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`와 사용자 문서 | 포맷과 전체 타깃 Clippy 검사를 통과했습니다. Windows x64 교차 빌드와 실행 파일의 버전·WebView2 로더 연결을 확인했습니다. |

남은 검증은 실제 Windows에서 실행한 뒤 기존 작업 공간의 복사본을 열고 대시보드, 붙여넣기, 내장 WebView2 차트를 확인하는 것입니다. [검증 로그](../../intelligence/verification-0.18.7)
