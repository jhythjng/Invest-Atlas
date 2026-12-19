# 0.19.5 Markdown 본문 글자 크기

| 단계 | 변경 파일 | 결과 |
| --- | --- | --- |
| 공통 설정과 조작 | `src/writing/reading_size.rs`, `src/settings.rs`, `src/workspace.rs`, `src/report_fullscreen.rs` | 기존 `layout.size`에 저장. 12–28 px 조절, 16 px 복원, 900×600에서 조절 버튼 표시. |
| 기본 렌더러와 원문 | `src/writing.rs`, `src/writing/outline.rs`, `src/telegram/view.rs`, `src/intelligence/{daily,view}.rs`, `src/library/{view,analysis_note}.rs` | Linux에서 세 화면, 전체 화면, Esc, SQLite 스키마 8 및 데이터 무결성, 재실행 후 설정을 확인. |
| 웹 리포트 | `src/library/{embedded_report,rich_report}.rs`, `assets/rich-report/{report.js,report.css}`, `scripts/verify-daily.cjs` | Chromium에서 본문과 편집기 크기 연동, 목차와 도구 모음 크기 유지, 기존 차트 재사용 확인. |
| 릴리스 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, `CHANGELOG.md`, `MIGRATION.md`, `DESIGN_REVIEW.md` | Rust 128개 및 ECharts 14개, 포맷, Clippy 통과. Windows x64 교차 빌드, PE와 버전 확인. |

남은 검증은 실제 Windows에서 프로그램을 열고 내장 WebView2의 글자 크기 조작과 설정 저장을 반복 확인하는 것입니다.

[검증 로그](../workstation/verification-0.19.5) · [화면](../../workstation/screens-0.19.5)
