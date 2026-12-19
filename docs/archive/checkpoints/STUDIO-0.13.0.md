# Studio 0.13.0 체크포인트

- `src/library/analysis_note.rs`, `src/library/view.rs`, `src/ui.rs`에 Markdown 붙여넣기·편집·미리보기, 추가·교체, 복사와 `.md` 저장을 구현했습니다.
- `src/library/store.rs`, `src/library/view.rs`에서 분석 버전 조회와 분석 본문만 복원하는 흐름을 구현했습니다. 스키마는 SQLite 3입니다.
- `Cargo.toml`, `Cargo.lock`, `assets/app.rc`의 배포 버전을 0.13.0으로 맞췄습니다.
- 자동 테스트 105개, 원본 0.2.0 백업 복원, Linux 붙여넣기·편집·미리보기·버전 복원·복사, Windows x64 교차 빌드가 통과했습니다. [검증 보고서](../workstation/VERIFICATION.md)
- Windows 실행 파일, 소스와 화면은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.13.0`에 보관합니다. 실제 Windows 실행, 배율, 한국어 IME와 파일 선택 창 검증이 남아 있습니다.
