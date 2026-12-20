# Investment Atlas Studio

개인 투자자가 **자료를 모으고(수집) → 종목과 생각을 정리하고(관리) → 매수·매도·보유를 판단하는(의사결정)** 과정을 한 곳에서 처리하는 Windows 데스크톱 프로그램입니다. 모든 기록은 이 PC에 저장됩니다.

## 화면 구성

사이드바는 투자 흐름 순서대로 다섯 영역만 보여 줍니다. 영역 안의 세부 화면은 상단 도구 막대의 탭으로 바꿉니다.

| 영역 | 상단 탭 | 하는 일 |
| --- | --- | --- |
| **홈** | 연구 데스크 | 오늘 할 일, 미분석 자료, 진행 중인 검토, 다가오는 재검토 일정 |
| **수집함** | 글로벌 인텔리전스 · 텔레그램 · 리서치 라이브러리 | 외부 리서치 붙여넣기(Ctrl+V), 텔레그램 분석, PDF 리포트 등록·읽기·주석 |
| **종목** | 관심 종목 · 포트폴리오 | 종목 검색·등록, 시세와 차트, 종목별 리뷰·가설·자료 모아 보기 |
| **기록** | 투자 일기 · 시장·산업 | 매일의 생각, 거시경제·산업 메모 |
| **의사결정** | 의사결정 · 투자 가설 · 캘린더 | 찬반 근거 연결, 단계별 검토, 최종 판단과 재검토 일정 |

전체 검색은 **Ctrl+K**, 설정과 백업은 사이드바 하단에 있습니다. 쓰지 않는 탭은 **설정 → 탐색 메뉴 → 화면 표시**에서 숨길 수 있습니다.

## 자주 쓰는 동작

- 연구 데스크의 **자료 가져오기**, **자료 찾기**, **투자 검토 열기**에서 일상 작업을 시작합니다.
- 저장한 리포트의 **검토에 연결**로 새 투자 검토를 시작하거나 진행 중인 검토에 찬반 근거를 추가합니다. [의사결정 워크스페이스 사용법](docs/workstation/DECISION_WORKSPACE.md)
- 리포트에서 문장을 선택한 뒤 **연구 메모**로 인용과 의견을 함께 보관합니다.
- 문서를 클릭하면 목차와 본문이 있는 집중 읽기 화면이 열립니다. **Esc**로 복귀, **Ctrl+F**로 본문 검색, **읽기 설정**에서 글자 크기와 테마를 조절합니다. [사용자 매뉴얼](docs/workstation/MANUAL.md) · [대화형 Markdown 작성](docs/research/INTERACTIVE_MARKDOWN.md)
- 외부 AI 리서치는 **수집함 → 글로벌 인텔리전스**에서 Ctrl+V로 붙여 넣거나 **＋ 글 올리기**로 올린 뒤 **전체 저장**으로 보관합니다. 분석글을 모으는 다른 화면도 버튼 하나 · Ctrl+V · 파일 끌어다 놓기로 똑같이 올립니다. [입력 규격](docs/intelligence/FORMAT.md) · [프롬프트](docs/intelligence/PROMPTS.md)

Investment Atlas Studio는 Windows용 개인 투자 연구 작업 공간입니다. 관심종목 등록 시 한국거래소 KIND의 국내 상장사 목록을 자동 갱신하며, 오프라인에서는 내장 목록이나 최근 갱신한 목록을 사용합니다. 홈에서 일기를 바로 쓰고, 종목별 리뷰와 투자 가설을 열어 지난 판단과 지금의 근거를 비교할 수 있습니다.

## 실행

Windows x64 배포 ZIP을 풀고, 같은 폴더에 있는 `WebView2Loader.dll`과 함께 `InvestmentAtlas.exe`를 실행하세요. 대화형 리포트는 Windows의 WebView2 Evergreen Runtime을 사용합니다. [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) 최초 실행은 빈 작업 공간이며 가상의 예시 자료를 선택적으로 추가할 수 있습니다.

- 일반 모드: `%LOCALAPPDATA%\InvestmentAtlas`
- 휴대용 모드: exe 옆에 빈 `portable.txt`를 만들거나 `InvestmentAtlas.exe --portable`로 실행. 데이터는 exe 옆 `data`에 저장됩니다.
- 격리된 테스트/다른 작업 공간: `InvestmentAtlas.exe --data-dir "D:\MyResearch"`
- 업데이트 절차와 이전 버전 복구는 [마이그레이션 안내](MIGRATION.md)를 참조하세요.

## 실제 구현 기능

- **리서치 라이브러리**에서 PDF를 열면 폭에 맞춰 연속으로 읽을 수 있습니다. **페이지 도구**를 펼쳐 목차·축소판·북마크·주석·인용을 이용하고, 필요할 때 분석이나 메모를 나란히 엽니다.
- **의사결정**에서 매수·매도·보유 질문지를 직접 수정하고 질문별 코멘트와 0–5점을 한 화면에서 기록합니다. 질문의 배점으로 총점을 계산하고, 판단 근거·실행 계획·다음 검토 조건을 수정 이력에 남깁니다.
- **관심 종목**에서 이름·종목코드·산업을 검색하고 가격과 등락률로 정렬합니다. 넓은 화면에서 선택 종목의 시세를 미리 보고 종목 개요나 관련 리포트를 엽니다.
- **종목 개요**에서 국내 일별 가격과 거래량을 1개월·3개월·1년 범위로 탐색합니다. **포트폴리오**에서 최신 리뷰의 기록 비중, 입력 범위, 산업별 노출을 확인합니다.
- **리서치 허브**에서 종목 · 해외 기업 · 산업 주제마다 받은 리서치, 리포트, 기록, 직접 연결한 텔레그램 분석을 한 목록으로 보고 자료별 검증 상태를 남깁니다. X 게시물은 글과 주소를 붙여 넣으면 출처와 추정 게시일이 함께 저장됩니다(접속 없음).
- **텔레그램**에서 분석 Markdown을 저장하고 제목·분석일·작성자별로 검색하거나 정렬합니다.
- **리서치 라이브러리**에서 종목, 상·하위 산업, 매크로 주제별로 자료를 탐색합니다. 리포트의 **연구 연결**에 해당 종목과 주제를 추가하고 공통 연결이 표시된 관련 리포트를 엽니다.
- 본문 편집에서 `[[`로 문서·종목·리포트를 찾아 링크를 삽입합니다. 읽기 화면에서 대상 항목을 열고 문서 정보에서 역참조를 확인합니다.
- 블록 편집에서 제목, 작업 목록, 표를 작성합니다. 블록을 삽입·복제·이동하고 직전 구조 작업을 취소할 수 있습니다.
- 리서치 라이브러리의 **보드**에서 분석 상태와 유형별로 리포트를 정리합니다. 필터·정렬·열·표시 방식을 이름으로 저장합니다.
- 연구 데스크에서 미분석 PDF와 최신 리포트를 보고, 우측 패널에서 중요 위험, 진행 검토, 관련 연구와 일정을 엽니다. 좁은 창은 **검토 현황**으로 패널을 열고 **Esc**로 닫습니다.
- `Ctrl+Tab`과 `Ctrl+Shift+Tab`으로 최근에 연 문서·종목·리포트 사이를 이동합니다. 문서 버전과 PDF 열람 위치를 보존합니다.
- PDF에 페이지 메모, 북마크, 선택 텍스트 강조를 저장하고 검색 결과에서 일치한 PDF 페이지를 엽니다. 주석은 원본 PDF와 별도로 관리합니다.
- 한국어 기본 Studio 테마, 밝은 테마와 어두운 테마, 영어 탐색 메뉴와 한영 병기 편집기, 글자 크기 조절, 접기/크기 조절 패널
- 연구 데스크, 연구 노트, 문서 탭, 읽기 전용 분할 보기, 창 및 마지막 작업 복원
- 기록 목록·상세와 종목 화면에서 삭제하고 상태 표시줄에서 직전 삭제 취소
- 홈 대시보드의 금리·유동성·정치·산업 점수와 카드별 코멘트 자동 저장
- 국내 상장사명·종목코드 자동완성, 종목 등록·수정·보유/관심 전환, 여러 종목과 연결하는 일기·리뷰·가설·자료 기록
- Markdown 편집과 미리보기, 슬래시 삽입, 선택 서식, 집중 작성, 감정 기록, 구조화된 리뷰, 사용자 질문지
- 자동 저장, 수동 스냅샷, 불변 수정 이력, 이전/현재 텍스트 및 수치 비교
- SQLite FTS5 + 한글 부분 문자열 검색, 날짜/태그 검색, 60개 단위 목록
- 파일 첨부 및 사본 저장, JSON/Markdown/CSV 내보내기, 새 기록 JSON 가져오기
- 일일/수동 전체 백업, SHA-256 및 SQLite 무결성 검증, 첨부 포함 복원, 복원 전 안전 백업
- PER 평가·희석·배당·연환산 수익률·민감도 표, 확률 검증 시나리오 계산
- 외부 전송 없는 AI 검토용 Markdown 복사와 미래 공급자 인터페이스

종목 연구의 **추적 지표** 탭은 직접 기록한 값과 리뷰 수치의 날짜별 추이를 보여 줍니다. 포트폴리오는 보유 종목별 최근 입력 비중을 산업별로 집계합니다. 국내 종목은 NAVER 증권에서 최근 거래일의 가격과 등락을 조회합니다. 거래 원장, DCF, 반복 알림은 후속 범위입니다.

## 개발

검증 환경은 Linux x64와 Windows x64 교차 빌드입니다. Rust 1.100.0, eframe 0.31.1 / egui_commonmark 0.20.0, rusqlite 0.34.0. Cargo.lock에 전이 의존성을 고정하며 현재 잠금 버전으로 빌드하려면 Rust 1.89 이상이 필요합니다. 빌드 시 최초 의존성 다운로드에 인터넷이 필요합니다.

```powershell
# 이 작업 공간에 설치된 로컬 도구 사용
. ./scripts/env.ps1
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked

# 검사 및 배포 파일 복사
./scripts/build-windows.ps1
```

일반 개발자는 Rust와 Windows C/C++ 툴체인을 별도로 설치해야 합니다. MSVC는 Visual Studio Developer PowerShell 및 Windows SDK `rc.exe`가 필요합니다. GNU는 MinGW의 `windres`와 링커가 필요합니다. 이 작업 공간은 한글 경로를 지원하는 LLVM-MinGW 및 GCC 정적 지원 라이브러리를 조합합니다. `.tools`는 개발 전용이고 배포에 필요하지 않습니다.

[사용자 매뉴얼](docs/USER_MANUAL.md) · [개발 지침](AGENTS.md) · [아키텍처](ARCHITECTURE.md) · [개발 현황](docs/archive/DEVELOPMENT_STATUS.md) · [변경 이력](CHANGELOG.md)

기술 참고: [eframe 0.31.1](https://docs.rs/eframe/0.31.1/eframe/), [Rust Windows 설치](https://rust-lang.github.io/rustup/installation/windows.html), [SQLite Online Backup API](https://www.sqlite.org/backup.html). 라이브러리 버전은 최신이라는 의미가 아니라 이 프로젝트에서 검증한 조합입니다.


Linux에서 Windows x64를 빌드하려면 Rust 타깃 `x86_64-pc-windows-gnullvm`을 설치하고 LLVM-MinGW를 PATH에 추가한 뒤 `scripts/build-windows-cross.sh`를 실행합니다.

이 스크립트와 Windows용 `scripts/build-windows.ps1`은 모두 `dist/InvestmentAtlas.exe`에 실행 파일을 복사합니다. GitHub Actions에서 받은 빌드가 크롬에서 막히면 [Windows 빌드 내려받기](docs/dev/WINDOWS_DOWNLOAD.md)를 봅니다. Linux에서 `scripts/package-windows.sh <배포 폴더> docs/workstation/screens-0.6.0`을 실행하면 소스, 화면 캡처, PDFium 라이선스, 체크섬까지 함께 묶습니다.

[마이그레이션](MIGRATION.md) · [테스트 결과](docs/archive/TEST_RESULTS.md) · [디자인 검토](docs/archive/DESIGN_REVIEW.md) · [단계별 체크포인트](docs/archive/checkpoints)
