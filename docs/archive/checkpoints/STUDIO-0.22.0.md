# 0.22.0 작업 체크포인트

기준 소스는 `911f6bf`의 0.21.0입니다. SQLite 스키마 8, 기존 리포트 저장 구조, PDF·WebView 렌더링 경로를 유지합니다. 배포된 0.21.0 샘플은 105개 계획·104개 성공·1개 실패였으며, 명세에 인용된 중단본과 구분했습니다.

| 단계 | 변경 및 검증 |
| --- | --- |
| 1 분석 | 0.21.0 실제 소스와 기존 감사 ZIP 대조. 캡처 드라이버가 연구 데스크에서 사이드바를 강제로 펼치는 경로와 문맥 없는 화면까지 달력을 표시하는 공통 분기 확인. |
| 2 공통 셸 | `ui.rs`, `workspace.rs`, `app.rs`. 그룹 탐색, 56pt 레일, 문맥별 인스펙터와 설정 저장. 900pt 실제 캡처와 Rust DPI 모의 검사. |
| 3 데스크와 가져오기 | `research_desk.rs`, `market_outlook.rs`, `import_material.rs`, 글로벌과 텔레그램 라우팅. 실제 집계, 최신 리서치, 시장평가 접기 및 Markdown 저장. |
| 4 종목 연구 | `research_view.rs`, `market_watchlist.rs`, `ui.rs`, `domain.rs`. 종목별 평가·시나리오, 검색·정렬·선택 복원, 가설·노트 증거 연동. 저장과 테스트를 확인했습니다. |
| 5–6 목록과 도구 | `src/library/surface.rs`, `workspace_actions.rs`, `ui.rs`, 웹 `report.css`. 라이브러리 미리보기와 버전 가져오기, 공통 기록 동작 및 Ctrl+K 검색 범위 확장. |
| 7–8 검증과 비교 | `src/ui_audit/`, `tests/workspace.rs`. 21개 화면과 6개 실제 크기, 220개 중 219개 성공, 1개 실패. 툴팁 단독 재시도 통과. Rust 135개, ECharts 14개, Chromium 21개 통과. Windows x64 교차 빌드 및 ZIP 검증. |

산출물은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.22.0/`에 있습니다. 다음 검증은 Windows 실제 실행, WebView2와 장치 DPI입니다. 남은 기능과 조작 범위는 [0.22.0 적용 범위](../workstation/STUDIO_0220.md)에 기록했습니다.
