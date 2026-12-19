# Studio 0.29.0 작업 체크포인트

기준 소스는 0.28.0의 `736a26a10e41ba0bf601204f26d71c9dc8547038`이다. 제공된 ZIP의 정적 시안과 감사 근거를 분석했다. 기존 소스는 네이티브 egui, Windows WebView2 리포트, SQLite 스키마 8을 사용한다.

| 단계 | 변경 파일과 상태 | 검사와 다음 작업 |
| --- | --- | --- |
| P0 · 검토 배치와 조건 | `decision_diagram.rs`, `decision_workspace.rs`, `decision_engine.rs`. 단계·폼·위험 배치, 지도, 적용 조건 표시, 승인 요약 읽기 구현 | 전체 자동 동선 63/63, 900×600과 3840×2160 위험 선택 재현 |
| P1 · 공통 메뉴 | `theme.rs`, `ui.rs`, `workspace.rs`, `workspace_actions.rs`, `settings.rs`, `library/surface.rs`, `intelligence/daily.rs`, `telegram/view.rs`. 최대 폭·PDF 위치·검색 미리보기 반영 | 4K 도구와 목록 행 좌표 측정. 18개 시안과 네이티브 또는 Chromium 화면을 비교 |
| P2 · 출시 검증 | `ui_audit/{mod,decision}.rs`. 1200×800, 조건 클릭, 상태 마지막 항목. `Cargo.toml`, 잠금 파일, Windows 버전 리소스 0.29.0 반영 | Rust 153 통과, 네이티브 296/296, 4K 재시험 36/36, Chromium 21 및 ECharts 14 통과. Windows x64 교차 빌드 |


남은 확인은 실제 Windows에서의 실행, 설치된 WebView2, 각 DPI와 OS 입력입니다. [디자인 검토](../DESIGN_REVIEW.md) · [검증 결과와 범위](../TEST_RESULTS.md)

명령 재현은 격리된 합성 작업 공간에서 수행한다.

```text
cargo fmt --all --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline
node --test tests/echarts_compat.test.cjs
InvestmentAtlas --ui-audit OUTPUT precise
```

감사의 원본 프레임, 시나리오별 완료 상태와 첨부의 36개 ID 재실행은 배포 감사 ZIP의 매니페스트를 확인한다.
