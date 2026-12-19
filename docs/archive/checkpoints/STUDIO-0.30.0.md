# Investment Atlas Studio 0.30.0 체크포인트

기준은 0.29.0 소스 `884efc1`과 첨부 자산 `Atlas_Desk_030.zip`입니다. 사용자 요청을 이번 변경 범위로 삼고, 번들의 `CODEX_PROMPT.md`를 세부 구현 규격으로 적용했습니다. 감사용 데이터와 시안의 수치는 비교에서만 사용했습니다.

| 단계 | 변경 파일과 상태 | 다음 확인 |
| --- | --- | --- |
| P0 · 배치 | `src/ui.rs`, `src/workspace.rs`, `src/research_desk.rs`. 22개 첨부 항목의 CRC를 확인하고 시안·규격·실제 화면·구조 자료를 대조했습니다. 데스크 전용 3000pt 상한, 반응형 검토 패널, 공통 최신 리포트 카드를 구현했습니다. 0.29.0 대조 빌드의 연구 데스크 5개 해상도 캡처는 5/5 통과했습니다. | 완료. 동일 픽스처로 두 버전 각각 5/5. 1920·2560·3840에서 최종 너비 1664·2304·3000pt. 제목 오프셋 17pt에서 0pt. |
| P1 · 데이터와 탐색 | `src/research_desk/rail.rs`, `src/decision_engine.rs`, `src/decision_workspace.rs`, `src/app.rs`, `src/market_outlook.rs`, `src/workspace_actions.rs`. 기존 데이터와 단계 ID를 사용하고 중복을 제한했습니다. 중간 Linux 빌드에서 데스크 직접 이동 20단계와 빈 상태를 통과했습니다. 초도 좁은 창 감사에서 닫기 이후 키보드 포커스와 드로어 재개방 스크롤 문제를 발견해 수정했습니다. | 완료. 최종 Linux 데스크 29/29, 직접 이동 20/20 단계. 추가 X11 배율 시나리오 6/6. 스키마 8 작업 공간 복사본의 원문·이력·첨부 해시 일치. |
| P2 · 회귀와 릴리스 | `src/ui_audit/{mod,plan,capture,fixtures}.rs`, `Cargo.toml`, `Cargo.lock`, `assets/app.rc`. 원본 감사 ID를 유지하며 배치·빈 상태·이동·드로어 검증을 추가했습니다. | 동일 114개 ID와 283단계 통과. 전체 Rust 157개, 수동 부하 1개, Chromium 21개와 ECharts 14개 통과. Windows x64 PE·로더·ZIP 검증 완료. 후속 확인은 실제 Windows 실행과 Windows 전용 입력 경계. |

첨부의 1440pt 제한은 공통 `theme::workspace`가 데스크보다 바깥쪽에서 폭을 확정한 데서 생겼습니다. 일반 메뉴와 Markdown 읽기는 별도의 기존 너비를 사용합니다. 상세 비교는 [디자인 검토](../DESIGN_REVIEW.md), 명령별 결과는 [검증 결과](../TEST_RESULTS.md)에 기록합니다.

빌드 커밋은 `85bd966cc2e1a1baa255fe9fb26595efee4bbdf6`입니다. Windows 호스트가 없는 클라우드에서 Windows 실제 실행, WebView2, Windows DPI 및 OS 입력 장치는 재현할 수 없습니다.
