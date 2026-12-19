# 0.19.3 리포트 전체 화면

| 단계 | 변경 파일 | 확인 |
| --- | --- | --- |
| 공통 창과 진입점 | `src/report_fullscreen.rs`, `src/ui.rs`, `src/telegram/view.rs`, `src/intelligence/daily.rs`, `src/library/view.rs` | 전체 화면 진입·종료, 원래 크기 복원, 세 메뉴에서 같은 리포트 유지. |
| 본문 포커스와 위치 | `src/library/embedded_report.rs`, `assets/rich-report/report.js`, `src/writing/outline.rs`, `scripts/verify-daily.cjs` | 내장 리포트 본문에서 Esc 전달, 일반 모드에서 별도 종료 이벤트 생략, 목차와 스크롤 위치 보존. |
| 릴리스 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc` | Windows x64 교차 빌드, ZIP 무결성 및 버전 검사. Windows 실기기 검증은 별도다. |

[검증 로그](../workstation/verification-0.19.3) · [화면 캡처](../../workstation/screens-0.19.3) · [사용 안내](../../workstation/MANUAL.md)
