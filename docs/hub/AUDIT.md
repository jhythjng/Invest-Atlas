# 리서치 허브 Phase 0 감사

작성 2026-12-20. 근거는 이 저장소의 소스(커밋 3bda435 기준)다. 이 문서를 쓰는 동안 소스는 바꾸지 않았다. 성능 수치는 아래 8절의 조건에서 한 번 잰 값이다.

## 1. 버전

| 항목 | 값 | 근거 |
| --- | --- | --- |
| 앱 버전 | 0.33.0 | `Cargo.toml` |
| 스키마 버전 | 8 | `src/database.rs` `SCHEMA_VERSION`, `src/telegram/store.rs` `migrate`(6·7 → 8) |
| 변경 기록 | 0.33.0 이후 `## 미출시` | `CHANGELOG.md` 맨 위 |

이전 작업은 모듈마다 나뉘어 있다. `Database::migrate`가 `library::migrate`(1 → 2, 2 안에서 주석 · 이미지 표 추가) → `intelligence::store::migrate`(3 → 4, 4 → 5) → `letters::migrate`(버전 없이 `CREATE TABLE IF NOT EXISTS`) → `telegram::store::migrate`(5 → 6 → 8) 순서로 부른다. 새 버전 9는 이 뒤에 둔다. 1 이상 8 미만에서 열면 이전 작업 전에 `before-*.sqlite3` 사본을 남기고(`Database::open`), 8보다 크면 "더 새로운 프로그램이 필요합니다"로 거부한다.

## 2. 테이블 대조

지시서 3절의 표는 코드와 일치한다. 다른 점과 빠진 표:

- `intel_report`에는 `saved_body`, `pdf_hash`가 더 있다(`src/intelligence/separate.sql`). 라이브러리와 분리된 뒤(버전 5) `intel_report.report`는 비어 있고 저장된 본문은 `saved_body`다. 지시서가 참고하라고 한 `intel_library_analysis_updated` 트리거는 버전 5에서 지워졌다. 지금 `intel_fts`는 저장 · 되돌리기 코드가 직접 갱신한다.
- 지시서에 없던 관련 표: `intel_note_images`, `research_files`, `research_pages`, `research_versions`, `research_estimates`, `research_filters`(저장된 보기), `research_affiliations`, `research_images`, `research_note_images`, `research_annotations`(주석), `letter_collections`, `letter_items`, `letter_notes`(투자 서한), `attachments`, `question_templates`, `settings`.
- 표가 없는 저장소: 텔레 블로그(구독은 환경설정 `feeds`, 글은 `cache/feeds-v1/*.json` 파일), 연구 컬렉션(환경설정), 증권사 리포트 목록(캐시 파일, 저장하면 리서치 라이브러리 리포트가 됨), 뉴스 · 공시(캐시).
- 삭제: 지시서는 "휴지통 메뉴 없음"이라고 했지만 코드에는 휴지통 이동 · 복구가 있다(`src/deletion.rs`, `md_board`의 **휴지통으로 이동**, 라이브러리 `deleted`). 하단 **삭제 취소**와 함께 쓴다.
- 사이드바: 지시서는 다섯 영역이라 했지만 지금은 홈 · 수집함 · 텔레 블로그 · 리서치 라이브러리 · 투자 서한 · 종목 · 테마 · 투자 일기 · 의사결정의 아홉 묶음이다(`src/workspace.rs` 사이드바 표). "새 영역을 만들지 않는다"는 원칙은 그대로 지킨다.
- 체크포인트 문서는 `docs/archive/checkpoints/STUDIO-*.md`에 있고 최근 작업은 `PLANS.md`로 인수인계한다. `USER_MANUAL.md`는 `docs/USER_MANUAL.md`다.

## 3. 저장소별 자료 한 건

| 저장소 | 입력 경로 | 저장 표 | 종목 연결 | 산업 · 주제 연결 | 출처 열 | 검증 열 | 검색 | 삭제 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 글로벌 인텔리전스 · 받은 리서치 | Ctrl+V, ＋ 글 올리기, 파일 끌어 놓기 → `store::stage_daily` → 미리보기 → **전체 저장**(`approve`) | `intel_source`(원문), `intel_report` | `intel_report_company` → `intel_company.stock` → `stocks` | `intel_report_industry.path` | `provider`(자유 문자열), `kind`, `external_id`, `meta.sources[]` | `meta.checks[]`, `intel_estimate.verified`, `flagged` | `intel_fts`(trigram) | `state`(saved → undone), 휴지통 |
| 텔레그램 분석 | 붙여넣기 저장 | `telegram_entries` | 없음 | 없음 | `channel` | 없음 | 목록 검색(LIKE) | `deleted` |
| 리서치 라이브러리 · 리포트 보관함 | PDF · Markdown 가져오기, 증권사 리포트 저장 | `research_reports`(+`research_files`) | `research_companies` | `research_links` → `research_entities`(industries · topics) | `meta`(기관 · 작성자 · 출처) | 없음 | `research_fts`(trigram) | `deleted`, `archived` |
| 매크로 · 산업 분석글, 종목 연구 · Markdown | `md_board` ＋ 글 올리기 · Ctrl+V | `documents`(kind macro · industry · note) | `entity_links`(종목 연구만) | 없음(종류만 매크로 · 산업) | `sources`(자유 문자열) | 없음 | `search_index`(unicode61) | `deleted`, 휴지통 |
| 투자 일기 · 리뷰 · 가설 · 판단 · 일정 | 기록 편집기 | `documents`, `document_versions` | `entity_links` | 태그 문자열 | `sources` | 없음 | `search_index` | `deleted`, 휴지통 |
| 텔레 블로그 | RSS · 텔레그램 미리보기 받기 | 파일 캐시(표 없음) | 없음 | 구독 분류(`Topic`, 자동 판정) | 구독 이름 | 없음 | 화면 안 검색 | 구독 해제 |
| 투자 서한 메모 | 서한 읽기 | `letter_notes` | 없음 | 없음 | 서한 | 없음 | 화면 안 검색 | `deleted` |

## 4. 빈틈 판정

- **G1 X 게시물이 일급 출처가 아니다: 확인됨.** `intel_report.provider`는 자유 문자열이고(`src/intelligence/model.rs` `Research::provider`), X URL을 알아보거나 게시물 번호로 중복을 막는 코드가 없다(`x.com`, `twitter.com` 검색 결과 없음). 다만 보고서별 `external_id`(JSON의 `report_id`)와 저장된 보고서의 고유 인덱스 `intel_saved_external`이 있어 `x:<번호>`를 넣으면 저장 단계 중복은 막을 수 있다. 계정별 신뢰 이력은 없다.
- **G2 저장소가 섬처럼 나뉜다: 확인됨.** 종목 화면 **타임라인** 탭은 `documents`만 보인다(`src/research_view.rs` `timeline_filters`, 종류 · 기간 필터). 연구 도구 **통합 검색**(`store::unified`)은 문서 · 종목 · 기업 · 산업 이름을 찾는 목록이지 한 대상의 자료 모음이 아니다. 앱 종목이 아닌 기업(`intel_company.stock IS NULL`)은 기업 모니터링 · 투자 발굴 목록에만 있고 자료를 모아 보는 화면이 없다.
- **G3 해외 종목이 2등급이다: 일부 확인.** 뉴스 · 공시 · 증권사 리포트 · 시세는 국내 종목코드 기반이다(`stock_news.rs`, `broker_reports.rs`, `quotes.rs`). 이번 범위에서 새 네트워크 호출은 금지이므로 이 빈틈은 허브(이미 모은 자료를 보여 주기)로만 메운다.
- **G4 글 단위 검증 관리가 없다: 확인됨.** 수치(`intel_estimate.verified`는 필수 칸이 모두 찼는지로 자동 판정, `store::ingest_relationships`)와 보고서 `meta.checks`(확인할 사항 목록), `flagged` 표시는 있다. 연구 데스크 브리핑에는 이미 "확인 필요" 묶음(표시 · 확인 사항 · 미검증 수치)이 있다(`store::dashboard` 조건 마지막 줄). 글 단위 상태(확인됨 · 반박됨 등)와 사실 · 추정 · 의견 구분, 출처별 기록은 없다.
- **G5 인텔리전스 산업 경로와 라이브러리 주제가 따로 있다: 확인됨.** `intel_industry.path`(예: `반도체/메모리/HBM`)와 `research_entities`(kind `industries` · `topics`, 이름에 `/` 경로)는 서로 참조하지 않는다. 이름 형식은 같은 `/` 경로라 같은 이름끼리 맞추기는 쉽다.

## 5. 해외 종목의 경로

- 앱 종목(`stocks`): 사용자가 **종목 추가**(`stock_form`)에서 이름 · 코드 · 거래소 · 통화를 직접 넣는다.
- 인텔리전스 기업(`intel_company`): 리서치를 저장할 때 `companies` 항목마다 `register_company`가 거래소+티커, 법인번호, 이름 · 별칭으로 기존 기업이나 앱 종목을 찾는다. 앱 종목과 같으면 `stock`을 그때 채운다. 이미 있는 기업도 저장 때마다 `stock=COALESCE(stock,?)`로 채운다. 투자 발굴에서 상태를 "편입"으로 바꾸면 앱 종목을 만들고 `stock`을 채운다(`discovery_status`).
- 앱 종목이 아닌 해외 기업은 연구 도구의 기업 모니터링 · 투자 발굴 목록과 통합 검색 결과에만 나온다. 그 기업의 자료 목록 화면은 없다(기업 행은 분류 · 메모 편집만 연다).

## 6. 인텔리전스 가져오기 경로

1. 입력: 받은 텍스트나 파일(`Input{name,text,json_only}`)을 `stage_daily`로 넘긴다. 일간 리서치 화면은 한 입력을 Markdown 한 편으로 읽는다(`parse_daily`, `whole_markdown`).
2. 원문 중복: 원문 전체의 SHA-256(`intel_source.digest`, 고유)이 같으면 새 행 없이 그 묶음을 다시 연다.
3. 파싱: JSON(`schema_version` 1)이나 머리말(`---`)이 있는 Markdown은 필드로, 아니면 제목과 본문만 읽는다(`import.rs`).
4. 초안: `intel_report`에 `state='draft'`로 넣고(`external_id`는 JSON `report_id`), `write_draft`가 `meta`, `digest`(정규화한 제목 · 본문 · 주요 필드의 해시, `item_digest`), `kind`, `provider`, 날짜 열을 채운다. 이력 `intel_history`에 "수신".
5. 미리보기: 같은 `digest`나 `external_id`의 저장된 보고서가 있으면 `duplicate`로 표시하고 저장 대상에서 뺀다(`ROW` 질의).
6. 승인: **전체 저장** → `approve` → 기업 · 산업 · 수치 · 관계를 등록하고 `state='saved'`, `intel_fts` 갱신.

열의 뜻: `provider`는 작성 주체 문자열(예: "Claude"), `kind`는 리포트 종류(매크로 · 산업 등), `external_id`는 원본 체계의 보고서 번호, `digest`는 내용 해시. X 게시물은 `external_id=x:<번호>`, `provider`에 계정, 본문에 붙여 넣은 글로 담을 수 있다. 계정 · URL · 게시 시각 추정 여부 · AI 모델 이름 · 프롬프트 이름을 담을 정해진 열은 없다.

## 7. 연구 도구 탭

| 탭 | 하는 일 | 허브와 겹침 |
| --- | --- | --- |
| 브리핑 | 기간별 산업 흐름, 오늘 · 매크로 · 보유 종목 · 확인 필요 등 묶음 건수 | "확인 필요" 묶음은 Phase 3 검증 필요 목록과 겹친다 |
| 통합 검색 | 문서 · 종목 · 기업 · 산업 이름 찾기 | 대상 고르기 입구로 쓸 수 있다 |
| 기업 모니터링 | 인텔리전스 기업 목록, 분류 · 산업 편집 | 해외 기업 허브의 입구 |
| 투자 발굴 | 앱 종목 밖 기업의 발굴 상태 | 같은 입구 |
| 산업 분류 | 산업 경로와 건수, 이름 바꾸기 | 주제 허브의 입구 |
| 근거 타임라인 | 검증된 수치 전망 비교(`observations`) | 종목 허브 보조 구역의 수치 요약 |
| AI 프롬프트 | 프롬프트 목록 복사 | Phase 1의 프롬프트 이름 선택 목록 |

## 8. 성능 기준선

조건: 이 컨테이너(리눅스), Python 3 내장 sqlite3(SQLite 3.53.1), 메모리 DB에 이 저장소의 스키마 파일(FTS · 트리거 제외)을 그대로 만들고 합성 10,000건(문서 4,000 · 라이브러리 리포트 2,000 · 인텔리전스 3,000 · 텔레그램 1,000, 종목 60 · 기업 80 · 3단계 산업 2줄기)을 넣은 뒤 `ANALYZE`. 20번 평균. 스크립트는 저장소 밖 임시 파일로 돌렸다.

| 질의(첫 60건, 날짜 내림차순) | 결과 | 시간 |
| --- | --- | --- |
| 앱 종목 하나: 문서 + 라이브러리 + 인텔리전스 | 60건 | 0.19 ms |
| 앱 종목 아닌 기업 하나 | 29건 | 0.04 ms |
| 주제 하나(하위 경로 포함): 인텔리전스 + 라이브러리 | 60건 | 2.89 ms |

`EXPLAIN QUERY PLAN`: 종목 기준 역조회는 모두 인덱스를 탄다(`entity_links_stock`, `research_companies_stock`, `intel_company_stock`, `intel_company_reports`). 지시서의 우려(기본키가 문서 쪽이 앞이라 종목 기준 인덱스가 없을 수 있음)는 해당하지 않는다. 주제 질의는 `path LIKE 경로||'/%'`가 인덱스를 못 써 `intel_report`와 `research_reports`를 훑는다. 10,000건에서 3 ms 아래라 지금은 인덱스를 더하지 않는다.

## 9. Phase 조정

- **이전 작업 하나로 묶는다.** 허브 표(출처 · 자료 출처 · 수동 연결 · 주제 짝 · 자료 상태 · 상태 이력)를 버전 9 하나에 만든다. Phase마다 버전을 올리면 같은 날 세 번 백업 사본이 생기고 얻는 것이 없다.
- **Phase 1은 기존 가져오기 경로를 그대로 쓴다.** X 게시물은 붙여 넣는 순간 머리말 있는 리서치 초안으로 바꿔(`external_id=x:<번호>`, 계정, 게시 시각) 기존 미리보기 · 승인 · 중복 검사 · 검색을 탄다. 이미 저장된 게시물이면 새 초안을 만들지 않고 저장된 글을 연다. 출처 상세는 승인할 때 같은 트랜잭션에서 `hub_item_origin`에 쓴다. `provider`의 기존 값은 옮기지 않는다(허브가 `provider`를 읽어 AI 출처로 보이게 하면 되고, 옮기면 되돌릴 일이 생긴다).
- **Phase 2의 허브는 화면 하나를 여러 입구에서 연다.** 앱 종목은 종목 화면 **타임라인** 묶음에 **모든 자료** 탭을 더한다(기존 기록 타임라인은 그대로). 앱 종목이 아닌 기업과 주제는 연구 도구 안의 허브 화면으로 연다(기업 모니터링 · 투자 발굴 행, 산업 분류 행, 명령 팔레트). 텔레그램 분석 · 매크로/산업 분석글은 연결 열이 없어 사용자가 직접 연결한 것만 나온다(`hub_link`, 선택지 a). 텔레 블로그는 표가 없는 파일 캐시라 이번 허브에서 뺀다.
- **Phase 3은 브리핑의 "확인 필요"와 겹치지 않게** 글 단위 상태만 새로 두고, 수치 · 확인 사항은 기존 열을 읽는다. 연구 데스크 카드는 하나만 더한다.
- **위험**: 다형 참조(`item_kind`,`item_id`)는 외래키가 없다. 소프트 삭제는 행을 남기고, 영구 삭제 경로(휴지통 비우기)에서 같은 트랜잭션으로 지운다. 이전 작업 전후 기존 행 해시 비교 테스트를 둔다.

## 10. 결정 사항과 권장안

지시서는 여기서 멈추고 묻게 했지만, 사용자가 "끝까지 작업"을 요청해 아래 권장안으로 진행한다. 바꾸고 싶으면 알려 주면 된다.

1. X 게시물 저장 위치 → **글로벌 인텔리전스의 기존 승인형 가져오기**(권장, 채택).
2. 버전 번호 → **올리지 않는다.** 0.33.0의 `## 미출시`에 적고, 버전 올리기는 출시 때 사용자에게 묻는다.
3. 앱 종목 허브 위치 → **종목 화면 타임라인 묶음의 "모든 자료" 탭**(권장, 채택). 오른쪽 보조 패널은 되살리지 않는다.
4. 연결 열이 없는 저장소 → **사용자가 직접 연결(hub_link)**(권장, 채택). 본문 일치만으로 허브에 넣지 않는다.
5. 새 크레이트 → **추가하지 않는다.** X URL 해석과 게시 시각 계산은 표준 라이브러리로 한다.
