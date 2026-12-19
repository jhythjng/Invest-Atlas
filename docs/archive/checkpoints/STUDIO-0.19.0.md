# 0.19.0 Telegram Intelligence 체크포인트

| 단계 | 변경 파일 | 확인한 결과 |
| --- | --- | --- |
| 1. 가져오기와 저장 | `src/telegram/feed/{schema.sql,input.rs,import.rs,time.rs,query.rs}`, `src/database.rs` | 공식 JSON의 단일 채널과 전체 계정 구조, 한국어 검색, 서울 자정, 파일·메시지 중복, 수정 이력, 스키마 7 전환과 구버전 백업 복원 테스트 통과. |
| 2. 수집함과 내보내기 | `src/telegram/feed/{view.rs,view/,export.rs}`, `src/intelligence/view.rs`, `src/library/view.rs` | Linux 폴더 드래그 앤 드롭, 감시 폴더, 어제 내보내기 확인. 원문·이력 재가져오기, 기간·채널·선택 범위 필터 테스트 통과. |
| 3. 기존 기능·AI 연결 | `src/telegram/feed/ai.rs`, `src/app.rs`, `src/ui.rs`, `src/knowledge_links.rs`, `src/research_view.rs`, `src/intelligence/daily.rs`, `assets/rich-report/report.js` | 만료·철회와 전송 범위 테스트, 로컬 모의 응답, Chromium 내부 링크 IPC 검증. |
| 4. 배포와 기록 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, `docs/telegram/`, `TEST_RESULTS.md`, `DESIGN_REVIEW.md` | Clippy·포맷 검사와 Rust 131개·ECharts 14개 통과. 1만·10만 건 성능 확인. Windows x64 교차 빌드 및 ZIP 검증. |

## 이어서 확인할 항목

- Windows에서 실행하고 WebView2 로딩, 파일 선택·드래그 앤 드롭, 가져오기와 내보내기를 확인한다.
- 사용자 Telegram Desktop 내보내기 샘플로 채널 범위와 미디어 경로 호환성을 확인한다. 현재 테스트 자료는 합성 파일이다.
- LM Studio 실설치와 사용자가 승인한 외부 공급자에 대해 연결을 확인한다. 실제 공급자 계정 테스트에는 API 사용 권한과 비용 조건을 적용한다.
- 의미가 비슷한 글을 찾는 AI 군집화와 Telegram 서버 직접 수집은 후속 범위다.

[구현 상세](../../telegram/IMPLEMENTATION.md) · [사용 안내](../../telegram/MANUAL.md) · [검증 로그](../../telegram/verification-0.19.0) · [화면](../../workstation/screens-0.19.0)
