# Phase 1 · 라이브러리 저장과 탐색

0.3.6 소스에서 작업을 시작했다. `src/database.rs`, `src/library/schema.sql`, `src/library/store.rs`, `src/app.rs`, `src/workspace.rs`, `src/ui.rs`에 스키마 2 마이그레이션, PDF 등록, 원본 SHA-256 중복 검사, 기존 기업 ID 연결, 라이브러리 메뉴를 추가했다. 파일 처리 및 SQLite 작업은 UI 스레드 밖에서 실행한다.

`cargo test --locked`에서 기존 테스트 59개가 통과했다. `cargo test --locked --test research_library -- --nocapture`에서 PDF 100건의 고유 원본 90개, 중복 10개를 확인했다. 다음 검증 항목은 분석 가져오기 및 렌더링이었다.
