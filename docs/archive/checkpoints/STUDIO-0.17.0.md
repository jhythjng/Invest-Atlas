# Studio 0.17.0 작업 체크포인트

2026-11-30 서울 시간. [전체 명세](../../intelligence/REQUIREMENTS.md) · [계획](../../intelligence/PLAN.md)

| 단계 | 주요 변경 파일 | 검증 항목 |
| --- | --- | --- |
| 1 | `src/intelligence/{model,store,view,schema}.*`, `src/database.rs`, `src/backup.rs`, `src/library/store.rs` | JSON·Markdown 배치와 원문, 승인·실행 취소·복구, 중복 재입력, 실패 시 PDF 파일과 트랜잭션 롤백 |
| 2 | `src/intelligence/{model,store,view}.rs`, `docs/intelligence/{FORMAT,PROMPTS}.md` | 같은 종목코드의 거래소 구분, 기존 보유 확인, 발굴 후보·명시적 관심 등록, 산업 이름 변경, 예제 파싱 |
| 3 | `src/intelligence/{store,view}.rs`, `src/market_history.rs` | 전망 변경률과 충돌, 같은 사건의 복수 출처, AI와 사용자 가설 판단 분리, 일기 스냅샷 |
| 4 | `src/{app,ui,workspace}.rs`, `src/intelligence/{view,shortcut}.rs`, `assets/rich-report`, `scripts` | 브리핑, 통합 검색과 색인 갱신, 기존 폴더와 백업 호환성, 오프라인 렌더링, Windows 패키지 |

현재 실행 증거와 결과는 원시 로그 및 검증 보고서에서 관리한다. 플랫폼별 처리 결과를 구분한다. [검증 로그](../../intelligence/verification) · [검증 보고서](../workstation/VERIFICATION.md)

다음에 이어서 할 일은 실제 Windows x64 환경에서 전역 단축키 등록·충돌·창 포커스와 WebView2의 PDF 저장을 샘플 데이터로 검증하는 것이다.

브리핑은 수신·승인된 리서치를 집계한다. 전망 차트의 가격 비교는 기존 국내 일별 시세 캐시 범위에서 작동하며 해외 종가 공급원은 후속 확장 항목이다.
