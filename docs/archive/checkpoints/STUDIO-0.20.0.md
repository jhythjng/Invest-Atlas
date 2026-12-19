# 0.20.0 문서 중심 작업 공간

## 복구 기준

0.19.5 소스 기준은 커밋 `287a949`입니다. 이전 Windows 패키지와 소스 ZIP은 0.19.5 배포 폴더에 있습니다. 화면 검증에는 0.19.5 SQLite의 테스트 복사본을 사용했습니다.

| 단계 | 주요 변경 파일 | 실행 검증 |
| --- | --- | --- |
| 공통 테마와 탐색 | `src/theme.rs`, `src/ui.rs`, `src/workspace.rs`, `src/settings.rs` | Linux에서 900×600부터 2560×1440까지 주요 화면 13개 확인. 사이드바 수동 접기 저장과 900px 설정 선택기 검사. |
| 문서 표면 | `src/document_viewer.rs`, `src/writing/{outline,reading_size}.rs`, `src/report_fullscreen.rs`, `src/library/{view,embedded_report,rich_report}.rs`, `assets/rich-report/` | 세 리포트의 본문, 초기 중복 표시 제거, 오른쪽 목차, 소형 팝업, Ctrl+F와 섹션 강조, 전체 화면과 Esc. Chromium에서 오래된 차트, 수식, PDF 출력, 167개 섹션, 28px 좁은 분할 화면과 넓은 표 확인. |
| 연구 목록과 저장 | `src/intelligence/{daily,briefing,store,view}.rs`, `src/telegram/{view,store}.rs`, `src/report_revisions.rs`, `src/library/analysis_note.rs` | 최신 저장 문서에서 요약 추출. 텔레그램과 글로벌 리서치의 저장, 초안 복원, 검색 및 이전 본문 검증. SQLite 스키마 8과 가져온 원문 보존을 확인. |
| 배포 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, `CHANGELOG.md`, `MIGRATION.md`, `DESIGN_REVIEW.md` | Rust 132개, ECharts 14개, 포맷과 Clippy 통과. Linux 실행, Chromium 렌더러와 Windows x64 PE 교차 빌드. |

실제 Windows, WebView2 런타임 및 Windows 배율별 조작 검증은 대기입니다. 다음 작업은 Windows x64에서 압축을 풀고 동일한 테스트 리포트로 100%, 125%, 150%에서 열람·분할 편집·PNG 및 PDF 출력을 반복하는 것입니다.

[화면](../../workstation/screens-0.20.0) · [검증 로그](../workstation/verification-0.20.0)
