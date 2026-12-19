# InvestmentAtlas Studio 0.32.0 체크포인트

개인 투자자가 자료를 근거로 연결하고, 위험을 검토하고, 판단 이유를 남긴 뒤 다시 찾는 흐름을 단순화했습니다.

| 파일 | 작업 |
| --- | --- |
| `src/decision_workspace/brief.rs` | 현재 검토의 우선 확인 항목, 가설, 찬반·확인 대기 근거, 승인한 판단 요약 |
| `src/decision_workspace.rs` | 검토 목록 검색, 판단 입력 순서, 저장된 판단 열람 |
| `src/ui_audit/decision.rs`, `src/ui_audit/plan.rs` | 자료에서 근거 열기, 위험 바로가기, 목록 검색, 저장된 이유와 검토일 검증 |
| `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, `docs/workstation/WINDOWS_UPDATE.md`, `docs/workstation/DECISION_WORKSPACE.md` | 0.32.0 빌드, 업데이트 안내와 사용 설명 |

첫 감사에서 새 리포트 검토에 종목이 연결되지 않았을 때 근거 바로가기가 표시되지 않았습니다. 빠른 검토의 시작 화면에서는 이미 연결한 근거부터 열 수 있게 수정했고, 900×600·1440×900·1920×1080에서 재검사했습니다.

릴리스 소스 커밋은 `433186a7a09fe7dfbc1cc62726ac58598bdc4386`입니다. Rust 163건, ECharts 14건, Linux UI 시나리오 45건이 통과했습니다. Windows 교차 빌드 및 패키지 검증 결과를 기록했습니다. [검증 결과](../TEST_RESULTS.md)

배포본, 화면 네 장을 포함한 감사 검증 자료, 변경 기록과 체크섬은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.32.0/`에 있습니다. 실제 Windows 실행과 WebView2 동작은 기기 확보 시 검증합니다.
