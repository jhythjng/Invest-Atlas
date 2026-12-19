# Studio 0.8.0 체크포인트

| 작업 | 변경 파일 | 확인 범위 |
| --- | --- | --- |
| 관심 종목과 포트폴리오 | `src/market_watchlist.rs`, `src/ui.rs`, `src/quotes.rs` | 가격·등락률·비중 정렬, 검색과 선택, 좁은 표와 넓은 미리보기, 등록과 리포트 열기 |
| 종목 개요와 차트 | `src/research_view.rs`, `src/company_overview.rs`, `src/market_history.rs`, `src/app.rs` | 실제 NAVER 일별 거래일·가격·거래량, 기간과 저장된 데이터, 종목 전환과 탭 유지 |
| 비중 근거와 데스크 | `src/portfolio_overview.rs`, `src/tracking.rs`, `src/market_dashboard.rs`, `src/research_desk.rs`, `src/workspace.rs` | 최신 단독 리뷰의 입력 비중, 누락 구분, 업종 집계, 시장 평가와 검토 대기, 관심 종목 최근 가격 |
| 릴리스 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, `examples/ui_gallery.rs` | 형식 및 Clippy, 기본 테스트 92개, 원본 0.2.0 및 백업 호환성, Linux 캡처와 Windows x64 교차 빌드 |

실행 파일, 전체 소스, 화면은 클라우드의 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.8.0`에 보관합니다. 실제 검사 결과와 원시 로그는 [검증 보고서](../workstation/VERIFICATION.md)에 있습니다.

다음 검증은 실제 Windows 실행, DPI·IME 및 기본 curl 시세 조회입니다. 원래 명세에서 남은 정규화 재무와 다중 가치평가, 거래 원장, AI 공급자 연결은 [단계별 구현 보고서](../workstation/PHASES.md)에 기록했습니다.
