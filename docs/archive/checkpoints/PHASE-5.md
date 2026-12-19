# Phase 5 · 검증 및 배포

- 변경 파일은 src/{app,database,domain,research_view,theme,ui,workspace,workspace_actions}.rs, tests/workspace.rs, examples/ui_gallery.rs, scripts/build-windows-cross.sh, Cargo 버전 메타데이터, 아이콘 및 글꼴 자산이다.
- 명령과 결과는 TEST_RESULTS.md, 다운로드물과 미완료 기능은 DESIGN_REVIEW.md 및 MIGRATION.md를 참조한다.
- Windows x64 EXE 교차 빌드 성공. Linux 네이티브 렌더러를 캡처했으며 실제 Windows 검증은 남았다.
- 클라우드와 예약 API에 한도 소진 이벤트 기반 트리거가 확인되지 않았다. 5시간 후 동일 작업 자동 재개 예약은 생성되지 않았다.
- 원본 ZIP, 변경 소스, 빌드·테스트 로그는 클라우드 작업 공간에 보존한다.
- 최종 파일은 /workspace/shared/downloads/InvestmentAtlas-Studio-0.3.0 에 저장한다. 이 클라우드의 루트 파일시스템은 읽기 전용으로 마운트되며 채팅 출력 경로는 제공되지 않았다.
- Windows 실행과 고급 편집 요구사항 등 다음 작업은 DESIGN_REVIEW.md의 남은 항목을 참조한다.
- 이어서 작업한 범위는 본문 첨부 이미지, 밸류에이션·시나리오·추적 지표의 Markdown 표, 관련 검증이다. 변경 파일은 Cargo.toml, src/{writing,ui}.rs, examples/ui_gallery.rs와 검증 문서다. Linux PNG 표시를 실제 캡처에서 확인했고 전체 기본 테스트 23개가 통과했다. 이후 XLSX를 추가했다. 재무 표 직접 셀 편집까지 추가했다. 다음 항목은 여러 셀 붙여넣기와 투자 블록별 편집 UI다.

- 여러 행 붙여넣기까지 구현했다. 개발은 현재 체크포인트에서 이어갔으며, 사용자 시간 선택이 확정된 재개 예약은 없다.
- 여러 행의 원자적 붙여넣기, 네 가지 투자 분석 표의 입력 필드와 명령 팔레트의 유형별 결과를 추가했다. 전체 테스트와 캡처를 갱신하고 Windows x64 교차 빌드를 생성했다. 남은 실기 검증은 Windows 실행·IME·DPI이며, 구현 미완료 항목은 DESIGN_REVIEW.md에 있다.
- 수집 자료 가설 라이브러리 검색과 금융 변화율 비교를 완료했다. 기본 테스트 33개, Clippy, Linux 캡처, Windows x64 교차 빌드와 ZIP 체크섬을 검증했다. 기존 SQLite 스키마 파일은 원본과 동일하다. 남은 실기 검증과 개발 범위는 DESIGN_REVIEW.md에 있다.

- 첨부 0.2.0 소스의 Database 및 백업 코드로 테스트 기록을 생성했다. Studio에서 SQLite 열기, 백업 검증·복원, 기존 본문·설정·수정 이력·첨부와 무결성을 확인했다. 로그는 docs/verification/migration-0.2.0.txt에 있다.
- 공시 실적과 추정을 구분하고 읽기 모드 인스펙터를 정리했다. 기본 테스트 34개, 별도 1만 건 테스트, Clippy, Linux 캡처와 Windows x64 교차 빌드를 확인했다. Windows 실기 실행·IME·DPI 검증과 추가 디자인 보완 범위는 DESIGN_REVIEW.md에 있다.

- 슬래시 블록과 팔레트 명령을 키보드로 실행하는 경로를 검증했다. `cargo test --locked` 기본 35개, Clippy, Windows x64 교차 빌드가 통과했다. Windows 실기 검증은 남았다.

- 설정과 편집기의 Linux 화면을 다시 캡처하고 Windows 파일과 소스 묶음을 갱신했다. 다운로드물은 클라우드의 /workspace/shared/downloads/InvestmentAtlas-Studio-0.3.0 에 있으며 지원 클라이언트에서 파일 링크를 열어 저장할 수 있다. Windows 실행·IME·DPI는 아직 미검증이다.

- 최종 교차 빌드와 36개 기본 테스트, Clippy, 서식 검사 및 1만 건 별도 테스트를 통과했다. 예제 갤러리는 종목 목록을 읽은 뒤 지정 화면으로 이동한다. Linux PNG 29개와 0.2.0 비교 3개를 포함했다. 실제 Windows IME·DPI·창 동작, 장시간 사용 검증 항목은 TEST_RESULTS.md와 DESIGN_REVIEW.md에 기록했다.

- 0.3.1 화면 개편은 src/{theme,app,ui,workspace,workspace_actions,writing,research_view,tracking,settings}.rs, examples/ui_gallery.rs, 글꼴 및 버전 메타데이터를 변경했다. 기본 테스트 37개, Clippy, 서식 검사, Windows x64 교차 빌드, 원본 0.2.0 백업 복원을 통과했다. Linux 화면 31개와 0.3.0 비교 3개를 제공한다. 실제 Windows 실행·DPI·IME는 미검증이다.

- 0.3.2 메뉴 개편에서 src/{workspace,workspace_actions,ui,writing,research_view,settings,theme}.rs, tests/workspace.rs, 예제 갤러리와 버전 메타데이터를 변경했다. 작은 창의 메뉴 이동 테스트를 포함해 기본 39개, Clippy, 서식 검사, Windows x64 교차 빌드를 통과했다. Linux 메뉴 캡처를 첨부했다. 실제 Windows 실행과 DPI 검증은 남았다.

- 0.3.3 시장 평가와 종목 자동완성은 src/{market_outlook,stock_suggest,app,lib,workspace,ui}.rs, tests/workspace.rs, 예제 갤러리와 버전 메타데이터를 변경했다. 기본 테스트 45개, Clippy, 서식 검사, Windows x64 교차 빌드와 Linux 스크린샷을 검증했다. 실제 Windows 실행과 한글 IME 확인은 남았다.

## 0.3.4 관심종목과 시장평가

- 변경 파일은 `src/{kind_catalog,stock_suggest,market_outlook,app,ui,lib}.rs`, `tests/workspace.rs`, `assets/kind-companies.csv`, Cargo 메타데이터, Windows 리소스와 배포 문서다.
- 상장사 조회, 내장 목록, 자동 갱신과 캐시, 등록 양식 채우기, 홈 카드별 코멘트 편집을 구현했다. 공개 카탈로그는 SQLite 밖에 저장한다.
- 기본 49개 테스트, 별도의 KIND 실서버 갱신과 1만 건 벤치마크, 0.2.0 작업 공간과 백업 읽기, Clippy, 서식 검사, Linux 네이티브 캡처 네 장, Windows x64 교차 빌드를 검증했다. 로그는 `docs/verification/kind-*-0.3.4.txt`에 있다.
- 이 버전에서 남은 실기 검증은 Windows 실행·자동 갱신·한글 IME·DPI다. 배포물은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.3.4`에 있다.

## 0.3.5 삭제와 복구

- 문서 8종과 종목의 목록·상세, 다중 선택, 공용 휴지통과 복구를 연결했다. 첨부·질문지·백업의 삭제·복구, 컬렉션 삭제, 시나리오 행 삭제, 시장평가 지우기, 가치 평가 초기화를 구현했다. 사용자 지표와 재무·비교 화면에서 원본에 접근할 수 있다.
- 변경 파일은 `src/{deletion,app,database,domain,backup,workspace,workspace_actions,ui,writing,tracking,market_outlook,research_view,review_compare,settings,lib}.rs`, `tests/{workspace,core}.rs`, `examples/ui_gallery.rs`, Cargo·Windows 버전 메타데이터와 사용자·검증 문서다.
- 기본 테스트 55개, 1만 건 벤치마크, KIND 실서버, Clippy, 서식 검사, 원본 0.2.0 백업 복원, Windows x64 교차 빌드와 PE 검증을 통과했다. Linux 실제 화면 5장을 만들었다. 다음 미검증 항목은 Windows 실기 실행·IME·DPI다.
- 배포물은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.3.5`에 있다. 원시 로그는 `docs/verification/delete-*-0.3.5.txt`에 있다.

## 0.3.6 국내 종목 주가

- 관심·보유 목록과 종목 상세에 NAVER 증권 일별 가격, 거래일과 조회 시각, 등락을 표시했다. 보이는 국내 종목의 5분 갱신, 수동 새로고침, 마지막 시세 캐시와 장애 표시, 날짜를 확인하는 리뷰 가격 복사를 구현했다.
- 변경 파일은 `src/{quotes,public_data,kind_catalog,app,ui,research_view,lib}.rs`, `examples/ui_gallery.rs`, Cargo·Windows 버전 메타데이터, 사용자 및 검증 문서다.
- 기본 테스트 59개, 별도 실서버 테스트 2개, Clippy, 서식 검사, 원본 0.2.0 백업 복원, Windows x64 교차 빌드와 PE 검증을 통과했다. Linux 실제 화면 4장을 보존했다. 남은 실기 검증은 Windows 실행·온라인 조회·한글 IME·DPI다.
- 배포물은 `/workspace/shared/downloads/InvestmentAtlas-Studio-0.3.6`에, 원시 로그는 `docs/verification/quotes-*-0.3.6.txt`에 있다.
