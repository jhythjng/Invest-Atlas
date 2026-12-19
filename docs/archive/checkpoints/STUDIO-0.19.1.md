# 0.19.1 텔레그램 분석 리포트 개편

| 단계 | 주요 변경 파일 | 확인 |
| --- | --- | --- |
| 1. 데이터 보존과 수집 기능 제거 | `src/database.rs`, `src/telegram/store.rs`, `src/telegram/legacy.rs`, `src/app.rs`, `src/intelligence/view.rs` | 0.19.0 소스 ZIP 확인. 스키마 7 테스트 작업 공간에서 게시물과 수정 이력을 보존하고 연결된 원문이 계속 읽히는지 검사. |
| 2. 리포트와 목록 | `src/telegram/dashboard.rs`, `src/telegram/view.rs`, `src/telegram/store.rs` | Markdown 외곽 펜스, 실제 제목, 분석 기준일, 작성자, 저장 순서, 검색, 백업 복원 및 8천 줄 원문 범위 Rust 검사. |
| 3. 앱 통합과 릴리스 | `src/knowledge_links.rs`, `Cargo.toml`, `assets/app.rc`, `docs/telegram/` | Rust 130개·ECharts 14개 통과. Linux에서 붙여넣기·저장·검색·개별 삭제·재실행을 검증하고 Chromium에서 주제 표·차트 확인. Windows x64 교차 빌드와 ZIP 검증 완료. Windows 실기기 실행은 남아 있음. |

원문만 저장하며 주제·요약은 열 때 계산한다. 신규 설치에는 이전 게시물 테이블을 생성하지 않는다. 기존 SQLite 작업 공간의 게시물은 보존하며 저장된 출처 링크로 읽을 수 있다. 업데이트 전에는 복사본 또는 별도 백업으로 복구 경로를 확보한다.

[검증 로그](../../telegram/verification-0.19.1) · [사용 안내](../../telegram/MANUAL.md) · [마이그레이션](../../../MIGRATION.md)
