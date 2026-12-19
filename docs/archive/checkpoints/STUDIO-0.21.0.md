# 0.21.0 AI UI 검토

기준 커밋은 `1d14141`입니다. 앱은 eframe/egui이고 리포트는 별도의 WebView 렌더러를 사용합니다. 새 검토 작업은 일반 데이터 폴더를 열기 전에 분기하고 일회용 합성 DB로 실행합니다. 네이티브 렌더러와 Playwright에서 얻은 증거를 각각 식별합니다.

구현 순서는 시나리오 명세, 네이티브 캡처 및 메타데이터, ZIP과 비교, 설정과 CLI, 실제 앱 및 브라우저 검증입니다.

## 체크포인트

| 단계 | 주요 파일 | 현재 검증 |
| --- | --- | --- |
| 1. 탐색과 합성 데이터 | `src/ui_audit/plan.rs`, `fixtures.rs`, `capture.rs`, `src/main.rs` | 메뉴에서 계획을 생성하고 데이터와 설정을 분리한 실제 eframe 인스턴스에서 검토했습니다. Rust 픽스처 검사가 통과했습니다. |
| 2. 캡처와 패키지 | `structure.rs`, `pack.rs`, `scripts/audit-web.cjs` | PNG와 실제 화면 크기를 기록하고 ZIP과 이전 실행 비교를 확인했습니다. Chromium 21개가 통과했습니다. 네이티브 표준 104/105, 툴팁 단독 재실행 1/1, 해상도 매트릭스 19/19, 이전 ZIP 차이 이미지 25개를 기록했습니다. |
| 3. 설정과 검증 | `panel.rs`, `src/settings.rs`, `docs/workstation/UI_AUDIT.md` | Linux 실제 설정의 생성 버튼으로 24개 시나리오와 ZIP을 확인했습니다. 실행 전후 격리한 일반 작업 공간의 SQLite 논리 내용 SHA-256은 일치했습니다. Rust 135개와 ECharts 14개가 통과했습니다. 배포 코드 `19fe698`에서 Windows x64를 교차 빌드하고 PE 실행 파일을 검사했습니다. |

Windows 장치의 WebView2, 디스플레이 배율, 시스템 파일 대화상자는 환경이 필요합니다.

최종 검토 ZIP 및 Windows x64 배포 파일은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.21.0/`에 있습니다. 다음 장치 검증은 Windows 실제 실행, WebView2, DPI 및 시스템 대화상자입니다.
