# Telegram Intelligence 개발 체크포인트

## 소스 조사와 기준점

0.18.9 소스는 eframe/egui 0.31.1과 rusqlite 0.34의 bundled SQLite를 사용한다. 앱의 기존 DB 워커, 내장 Markdown/ECharts 리포트, 유효한 작업 공간 스냅샷, 종목 ID 및 산업 분류를 사용한다. API는 `src/integrations.rs`에 공급자 트레이트가 있으며 실제 LM Studio 또는 외부 API 클라이언트는 없다. 이전 소스 ZIP과 바이너리는 다운로드 폴더에 보관했고 작업 브랜치는 `telegram-intelligence`다.

공식 Telegram Desktop의 JSON 작성 코드에서 단일 대화의 `name/type/id/messages`, 전체 계정의 `chats.list`와 `left_chats.list`, `text_entities`, 전달·답글·시각·미디어 필드를 확인했다. 작업 공간에서 기존 `result*.json` 파일은 발견하지 못했다. 검증에는 공식 구조에 맞춘 합성 자료를 사용한다. [공식 작성 코드](https://github.com/telegramdesktop/tdesktop/blob/dev/Telegram/SourceFiles/export/output/export_output_json.cpp)

## 구현 순서

1. 스키마 7, 공식 JSON 정규화, 파일·메시지 식별과 시각 처리
2. 수집함, 분류·검색, 기간별 JSON, 폴더 감시
3. 기존 종목·산업·리포트 참조와 권한 확인을 거친 AI 작업
4. 자동·UI 검증, 성능 측정, Windows 릴리스

## 구현과 검증

- 스키마 7과 모델·시간·파일·질의·출력 모듈을 `src/telegram/feed/`에 추가했다. `src/database.rs`가 기존 데이터의 업그레이드 전 SQLite 파일을 만든다.
- `src/telegram/feed/view/`가 수집함, 채널, 가져오기, 검색, 권한과 분석을 처리한다. `src/intelligence/view.rs`와 `src/intelligence/daily.rs`가 글로벌 인텔리전스 탭과 역참조를 연결한다.
- `src/app.rs`, `src/ui.rs`, `src/knowledge_links.rs`, `src/research_view.rs`, `src/research_context.rs`, `src/library/view.rs`와 `assets/rich-report/report.js`가 기존 화면과 저장 리포트의 내부 참조를 연결한다.
- Rust 단위 검사에서 공식 형식의 합성 자료, 중복과 수정 이력, 손상 파일, KST 기간, 한국어 검색, 권한 없는 요청 차단과 복구를 확인했다. 로컬 모의 OpenAI 호환 서버에서 허용 자료만 들어간 HTTP 요청과 응답을 확인했다. 실제 공급자 계정이나 비용 결제를 사용하지 않았다.
- 합성 게시물은 클라우드 Linux의 메모리 SQLite에서 10,000건 가져오기 1,268ms·검색 32ms, 100,000건 가져오기 12,636ms·검색 318ms였다. 파일 읽기부터 파싱·삽입·인덱싱까지 포함하며, 각 검색은 500건과 5,000건이 일치했다. 실제 사용자 PC나 디스크 SQLite의 수치와는 조건이 다르다. [성능 로그](verification-0.19.0/performance.log)
- Linux 앱에서 파일 관리자의 폴더를 끌어 놓아 이름이 같은 JSON 두 개의 채널 게시물 5건을 가져왔다. 실제 어제 버튼으로 2개 채널 4건을 저장했고, 감시 폴더에 추가한 파일에서 1건이 들어왔다. SQLite 무결성 검사도 통과했다. [앱 검증 로그](verification-0.19.0/native.log)
- Windows x64를 교차 빌드하고 GUI 실행 파일과 WebView2 로더의 AMD64 형식, 로더 연결, 버전 0.19.0을 확인했다. 실제 Windows 실행과 실제 AI 공급자 연결 검증은 남아 있다. [빌드 로그](verification-0.19.0/windows.log) · [릴리스 체크포인트](../archive/checkpoints/STUDIO-0.19.0.md)
