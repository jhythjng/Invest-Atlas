# Phase 1 · 기반

- 기준 소스는 첨부된 0.2.0 ZIP과 루트 명세다. 사용자 데이터나 이전 EXE는 ZIP에 없다.
- eframe을 유지하고 SQLite 스키마 v1, 앱 ID, 데이터 경로와 백업 포맷을 유지하기로 했다. Windows 네이티브 제목 표시줄을 유지해 OS 창 제어 기능을 사용할 수 있도록 한다. WebView2와 개발 서버는 필요하지 않다.
- 변경 파일은 Cargo.toml, build.rs, src/main.rs, src/theme.rs, src/workspace.rs, src/app.rs, src/ui.rs 및 assets/app.rc다.
- 다음 검증은 Linux 빌드와 렌더링, Windows 교차 빌드, 복사본 데이터 호환성 확인이다. 실제 데이터 교체 전 백업 절차는 마이그레이션 안내를 참조한다.
- 자동 재개: 예약 도구의 시간/조건 모니터와 클라우드 기능을 확인했다. 사용 한도 소진 이벤트와 동일 작업 재개를 연결하는 기능은 확인되지 않아 예약 ID가 없다.

- 기존 Cargo.toml의 Linux UI 빌드 실패를 X11 기능 활성화로 해결했다. 기반 변경 후 기본 테스트 19개 통과, 2개 제외.
