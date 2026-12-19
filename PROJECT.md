# Investment Atlas Studio

Investment Atlas는 개인 투자자가 자료를 모아 다시 찾고, 원문과 자신의 해석을 연결해 매수·매도·보유를 판단하는 Windows 데스크톱 프로그램이다. 판단과 재검토 조건을 기록해 어떤 사실이 결론을 바꿨는지 추적한다. [빌드 선언](Cargo.toml)

## 투자 연구 흐름

| 단계 | 현재 지원하는 일 | 코드 출발점 |
| --- | --- | --- |
| 시장과 기업 탐색 | 홈에서 미국·한국 국채 금리, 환율, 미국 유동성, 위험 심리, 지수와 국내 업종·수급으로 본 투자 환경 확인, 금리·유동성·정치·산업 점수와 코멘트 기록, 국내 상장사 검색, 시세와 일별 거래량 조회 | [투자 환경](src/market_pulse.rs) · [시장 평가](src/market_outlook.rs) · [상장사 카탈로그](src/kind_catalog.rs) · [일별 가격](src/market_history.rs) |
| 외부 리서치 수신 | Markdown·JSON·TXT 임시 저장과 승인, 원본 PDF 연결, 글로벌 브리핑과 발굴 후보 확인, 공개 텔레그램 채널과 네이버 블로그 구독(여러 주소·파일 한꺼번에, 텔레그램 계정의 구독 채널 불러오기)·읽기·보관 | [수신과 저장](src/intelligence/store.rs) · [리서치 포맷](docs/intelligence/FORMAT.md) · [텔레 블로그 구독](src/feeds.rs) |
| 자료 읽기와 연결 | 리서치 라이브러리의 매크로·산업 Markdown 분석글 관리, 종목별 리포트 PDF와 AI 분석 Markdown, 종목 연구 글과 코멘트, 리포트 보관함의 PDF 검색·북마크·주석·인용, 컬렉션으로 묶기 | [리서치 라이브러리](src/research_library.rs) · [종목 리포트](src/stock_reports.rs) · [리포트 보관함](src/library/view.rs) · [컬렉션](src/collections.rs) |
| 판단 근거 쓰기 | 일기·기업 리뷰·투자 가설·메모, Markdown 및 블록 편집, 문서·기업·리포트 링크와 역참조 | [문서 모델](src/domain.rs) · [편집](src/writing.rs) · [문서 연결](src/knowledge_links.rs) |
| 가정 검토 | 과거 리뷰 비교, 기록 지표 추이, PER 평가와 시나리오 분석, 최근 리뷰의 입력 비중을 바탕으로 한 포트폴리오 보기 | [리뷰 비교](src/review_compare.rs) · [추적 지표](src/tracking.rs) · [계산](src/analytics.rs) · [포트폴리오](src/portfolio_overview.rs) |
| 의사결정과 재검토 | 리포트에서 원문 버전을 찬반 근거로 연결, 단계별 검토, 가치 평가와 위험 검증, 최종 판단과 재검토 조건 기록 | [근거 연결](src/decision_workspace/report_link.rs) · [판단 모델](src/decision_engine.rs) |
| 기록 관리 | 자동 저장, 버전·휴지통 복구, 첨부를 포함한 전체 백업과 복원 | [저장 워커](src/app.rs) · [삭제·복구](src/deletion.rs) · [백업](src/backup.rs) |

## 개발 철학

- **근거 중심.** 원문, 사용자 해석과 판단을 구별하고, 과거 기록을 유지해 결론이 바뀐 이유를 추적할 수 있게 한다.
- **로컬 우선.** 연구 기록·PDF·첨부를 로컬 작업 공간에 보관한다. 인터넷이 없을 때도 기록 열람·편집과 내장 리포트 렌더링을 제공한다. 국내 종목 목록, 시세, 홈의 시장 지표와 구독한 채널·블로그의 새 글은 공개 데이터 연결에 의존하며 캐시를 활용한다. 텔레그램 계정 연결은 사용자가 직접 로그인할 때만 텔레그램 서버에 접속하며, 세션은 이 컴퓨터의 데이터 폴더에만 두고 백업에 넣지 않는다. [데이터 경로](ARCHITECTURE.md)
- **사람이 판단.** 점수와 수익률은 입력한 근거를 비교하는 도구다. 미평가와 0점, 기록 비중과 실제 거래 내역, 저장된 가격과 갱신 여부를 구분한다. [판단 모델](src/decision_process.rs) · [기록 비중](src/portfolio_overview.rs)
- **AI는 검토 보조.** 현재는 AI 검토용 Markdown 복사, 외부에서 작성한 분석 붙여넣기·불러오기, 구조화된 내용의 검토·적용을 제공한다. 공급자 인터페이스는 정의되어 있으며 앱에 연결된 AI API 클라이언트는 없다. 향후 연동에서는 전송 대상과 범위에 대한 명시적 동의를 전제로 한다. [검토 패킷](src/integrations.rs) · [분석 입력](src/library/analysis_note.rs) · [라이브러리 분석 도구](src/library/view.rs)

기능 사용 방법은 매뉴얼, 개발 후보와 검증 과제는 로드맵에 둔다. [사용자 매뉴얼](docs/workstation/MANUAL.md) · [ROADMAP.md](ROADMAP.md)
