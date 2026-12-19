# 0.19.2 텔레그램 목록과 읽기 화면

| 단계 | 변경 파일 | 확인 항목 |
| --- | --- | --- |
| 첫 화면 | `src/telegram/view.rs`, `src/telegram/store.rs`, `src/telegram/mod.rs` | 리포트 목록 우선 표시, 최초 저장 시각 동률 정렬, 검색 유지, 개별 행 선택. |
| 읽기 화면 | `src/telegram/view.rs`, `assets/rich-report/report.js`, `assets/rich-report/report.css` | 본문·목차 분리, 제목으로 이동, 좁은 창에서 접이식 목차, 표 및 ECharts. |
| 릴리스 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc` | 0.19.2 Windows x64 빌드와 ZIP 무결성. 실제 Windows 실행은 별도 검증. |

SQLite 스키마는 8이다. 이전 버전에 저장한 Telegram Markdown과 게시물·이력은 기존 작업 공간에서 보존한다.

[사용 안내](../../telegram/MANUAL.md) · [검증 로그](../../telegram/verification-0.19.2) · [화면](../../workstation/screens-0.19.2)
