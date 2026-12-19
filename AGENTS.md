# Investment Atlas 개발 지침

사용자의 현재 요청에서 범위와 완료 조건을 확인한다. 기능과 저장 구조의 현행 동작은 소스와 테스트에서 검증한다. 요구사항, 이전 설계와 검증 로그는 해당 시점의 기록으로 읽는다. 이 지침은 Codex와 Claude Code에 공통으로 적용한다.

## 작업에 맞는 문서만 읽기

아래에서 관련 행을 고른 뒤 해당 문서의 필요한 절과 소스부터 확인한다. 저장소 전체 요약이나 이력 전체를 매 작업의 컨텍스트에 넣을 필요는 없다.

| 작업 | 먼저 볼 곳 |
| --- | --- |
| 제품 목적, 기능 범위, AI 연동 경계 | [PROJECT.md](PROJECT.md) |
| 화면, 색상, 문구, 키보드와 한글 입력 | [DESIGN.md](DESIGN.md) |
| 모듈 간 연동, 저장, 마이그레이션, 백업 | [ARCHITECTURE.md](ARCHITECTURE.md) · [MIGRATION.md](MIGRATION.md) |
| PDF, Markdown 확장, 차트와 계산기 | [아키텍처의 리포트 경로](ARCHITECTURE.md#리포트-렌더링과-저장) · [작성 형식](docs/research/INTERACTIVE_MARKDOWN.md) |
| 우선순위 결정, 여러 단계 작업, 인수인계 | [ROADMAP.md](ROADMAP.md) · [PLANS.md](PLANS.md) |
| 릴리스, 변경 기록, 이전 검증 근거 | [CHANGELOG.md](CHANGELOG.md) · [검증 보고서](docs/archive/workstation/VERIFICATION.md) |

이전 요구사항의 원문이 필요할 때만 해당 항목을 찾아본다. [Studio 리디자인](docs/archive/STUDIO_REQUIREMENTS.md) · [연구 라이브러리](docs/research/REQUIREMENTS.md) · [연구 작업 공간](docs/archive/workstation/REQUIREMENTS.md)

## 구현과 기존 기능 보호

- 기존 진입점과 사용자 데이터를 따라가며 변경 범위를 잡는다. 기존 저장 API, UI 컴포넌트와 검증기를 재사용하고 관련 없는 정리를 섞지 않는다.
- 일정한 의미를 가진 ID, 저장 필드, 이력, 첨부, PDF 원본, 백업 호환성을 유지한다. DB나 직렬화 변경은 이전 데이터, 마이그레이션 이후 다시 열기, 오류 시 상태를 함께 확인한다. 휴지통 이동과 복구에서는 연결과 이력 보존을 확인한다.
- 자동 저장이나 화면 전환을 바꾸면 저장 성공과 실패, 재시도, 종료 및 다시 열기를 확인한다. 웹 리포트는 원문 보존과 내장·독립 렌더러 공통 검사 경로를 유지한다.
- 실데이터 대신 테스트 픽스처, 새 데이터 폴더 또는 폐기 가능한 복사본을 사용한다. 사용자 조사 자료, 토큰, 로컬 개인 경로는 로그나 인수인계에 남기지 않는다. 외부 AI 전송은 사용자에게 승인받은 범위에서만 설계한다. [제품 경계](PROJECT.md#개발-철학)

## 변경에 맞는 검증

| 범위 | 확인 방법 |
| --- | --- |
| Rust | 관련 통합 테스트나 이름 필터부터 실행한다. 예를 들어 라이브러리는 `cargo test --locked --test research_library`로 확인한다. 공통 저장·UI·릴리스 변경은 전체 테스트, 포맷, Clippy까지 확인한다. |
| 저장·복원 | `tests/core.rs`, `tests/research_library.rs`의 회귀 검사를 선택한다. 호환성 변경은 기존 작업 공간과 전체 백업을 독립적으로 확인한다. [구조와 검증](ARCHITECTURE.md#빌드와-검증) |
| 리포트 JS | `node --test tests/echarts_compat.test.cjs`와 렌더러 변경에 해당하는 Chromium 경로를 확인한다. [실행 방법](ARCHITECTURE.md#빌드와-검증) |
| UI | 관련 화면의 정상·빈 상태·오류와 좁은 창을 확인한다. 필요하면 다크·라이트, 한국어 IME, 키보드 이동을 추가로 확인한다. [디자인 검증](DESIGN.md#화면-검증) |
| 문서만 변경 | 링크와 명령의 출처를 확인하고 기능 파일에 변경이 없는지 비교한다. |

Rust 전체 검사 명령은 `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`이다. 결과는 직접 실행, 기존 기록 확인, 미실행을 구분한다. Windows 교차 빌드와 실제 Windows 실행도 별도로 기록한다. CI 빌드 링크를 알릴 때는 실행 요약의 다운로드 서버를 보고, 다시 빌드됐으면 새 실행의 링크와 `Hash :` 값을 알린다. [Windows 빌드 내려받기](docs/dev/WINDOWS_DOWNLOAD.md)

## 마무리와 인수인계

작업이 여러 단계이거나 세션을 넘기면 계획에 현재 상태, 변경 파일, 검증 명령과 결과, 이어서 할 첫 일을 남긴다. 기존 체크포인트는 근거가 필요할 때만 연다. 사용자에게 보이는 변경은 미출시 항목에 기록하고, 문서 체계처럼 후속 작업에 영향을 주는 관리 변경도 한 줄로 남길 수 있다. [계획 관리](PLANS.md) · [변경 기록](CHANGELOG.md)
