# Studio 0.26.0 작업 체크포인트

## 시작 기준
0.25.0 배포 소스 ZIP의 CRC와 현재 작업 트리의 소스·에셋·테스트·스크립트 190개 파일을 바이트 단위로 확인했다. 복구 기준은 기존 0.25.0 배포 ZIP이다. 각 단계의 구현 및 검증 범위는 아래에 기록한다.

- P0. 실제 접기/펼치기 제어, 목록 폭, 읽기 경로, 차트와 표 검증.
- P1. 공통 가져오기와 수신함, 문서별 선택 인용·메모, 읽기 세션, 대량 목록.
- P2. 가설 검증 조건과 당시 판단, 보관·복원.
- P3. 실제 네이티브 화면과 Chromium 검증, 기존 DB 복제본과 백업 복원, Windows 빌드, 패키징.

## P0 결과
사이드바를 접은 뒤 Dashboard로 다시 이동하는 이전 시나리오에서 접힘 설정이 그대로 유지되는 원인을 확인했다. `ui_audit/{plan,capture}`, `workspace`에서 두 토글을 실제로 클릭하고 반대 동작의 버튼명, 그룹 표시와 상태값이 일치해야 통과하도록 변경했다. `library/surface`, `portfolio_overview`와 일반 기록의 행 너비를 제한했다. 1차 네이티브 표준 검사 출력은 별도로 보관했다.

## P1 결과
`intelligence/view`, `import_material`, `document_viewer`, `library/store`, `research_desk`에서 수신함 경로, 미열람 필터, 열린 문서 탭, 본문 일치 비교 및 검색 유형을 개선했다. `library/reader_notes`, `assets/rich-report/reader-notes.js`는 문서별 인용과 메모를 settings에 저장한다. 합성 자료로 문장 선택, 메모 추가, 재열람, 삭제를 Chromium에서 확인했다. 읽기 설정과 차트 설정은 서로 독립적이다.

## P2 결과
`domain`, `ui`, `decision_process`, `decision_wizard`, `research_desk`에서 가설 검증·무효화 조건·검토일, 스냅샷 시점의 결론과 사후 관찰을 기록한다. 이전 자료에서 저장되지 않았던 과거 결론은 추정하지 않는다. `company_overview`는 종목과 연결한 인용·메모를 표시한다.

## P3 · 데이터 복원
독립된 0.25 작업 공간 복사본을 GUI에서 열고 닫은 뒤 논리 데이터와 PDF 해시를 대조했다. SQLite 스키마는 8이다. 차트 보기 설정과 메모의 실제 백업 복원 테스트 통과. 상세 수치 및 재실행 결과는 TEST_RESULTS.md에 기록한다.

## 최종 구현 및 재검증

- P0 · `src/ui_audit/plan.rs`, `capture.rs`, `src/workspace.rs`, `src/library/surface.rs`, `src/portfolio_overview.rs`. 실제 토글 검증과 목록 폭 조정. 최종 232/232, 21개 메뉴. 900×600의 경계 후보 9건은 검토 ZIP에 기록했습니다.
- P1 · `src/search_facets.rs`, `workspace_actions.rs`, `import_material.rs`, `src/intelligence/store.rs`, `src/document_viewer.rs`, `src/library/reader_notes.rs`, `assets/rich-report/reader-notes.js`, `src/library/rich_report.rs`, `vendor/tiny_http/src/util/task_pool.rs`. 복합 조건과 저장, 쪽 단위 결과, 동일 본문·유사 제목의 구분, 문서별 주석·탭. 고유 인용과 모호한 인용 재연결은 Chromium 반복 실행 3/3.
- P2 · `src/decision_process.rs`, `decision_wizard.rs`, `ui.rs`, `domain.rs`, `research_desk.rs`, `company_overview.rs`. 저장한 결론과 이용 가능한 시세의 날짜·출처를 고정하고 사후 관찰 및 원인 분류를 보관합니다. 기존 질문지, 이력, 백업 회귀 검사 통과.
- P3 · `examples/measure_library.rs`, `scripts/audit-visual-reader.cjs`, `scripts/check-reader-notes.cjs`, `scripts/check-reader-session.cjs`, `tests/core.rs`. Rust 142/142 실행 통과, 제외 5. PDF 250쪽, 합성 자료 100·1000건, 읽기 600초. Windows x64 교차 빌드와 ZIP 무결성 검사. 상세 근거는 루트 TEST_RESULTS.md를 참조하세요.
- 남은 플랫폼 검증은 Windows 실기에서 기존 작업 공간 복사본을 열고 WebView2 본문·Ctrl+V·한글 IME·다중 DPI·인쇄 및 파일 대화상자를 확인하는 일입니다. 소형 창 경계 후보 9건과 수 시간 단위의 작업 세션도 별도 확인이 필요합니다.
