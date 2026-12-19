# AI UI 검토 자료 생성

**설정 및 백업 → AI 연결 → AI UI 검토 자료 생성**에서 **검토 자료 생성**을 누릅니다. 기본 저장 위치는 문서 폴더 또는 사용자 홈의 `InvestmentAtlas UI Audit`이며 다른 폴더를 선택할 수 있습니다. 기본값은 표준 검토입니다. 세부 조건에서 전체 또는 선택 메뉴, 창 크기, 문서 본문 크기, 테마, 상호작용 캡처와 이전 ZIP 비교를 선택할 수 있습니다. 생성 중 진행률, 캡처 수, 성공·실패 수를 확인할 수 있습니다. 중지하면 완료한 항목을 묶습니다. 실패 재시도와 중단 후 재개는 각 실행의 결과를 별도 ZIP으로 저장합니다. **중단된 검토 ZIP 열기**로 앱을 다시 시작한 뒤에도 남은 시나리오를 실행할 수 있습니다.

| 방식 | 기본 창 크기 | 범위 |
| --- | --- | --- |
| 빠른 | 1440 × 900 | 메뉴 기본 화면과 대표 리포트 열람 |
| 표준 | 1440 × 900, 1920 × 1080, 대표 메뉴 900 × 600 | 주요 조작과 16·18·24·28 본문 |
| 정밀 | 900 × 600부터 3840 × 2160까지 7종 | 모든 기본 메뉴 크기, 기본 크기에서 라이트 테마와 상세 시나리오 |

창 크기는 egui 논리 포인트입니다. 캡처 PNG의 실제 픽셀, 디스플레이 배율, 브라우저 CSS 크기는 해당하는 경우 따로 기록합니다. 화면 크기를 플랫폼이 허용하지 않으면 실행 실패 또는 미검증으로 기록합니다.

## 개발자 실행

```sh
export ATLAS_BUILD_COMMIT=$(git rev-parse HEAD)
cargo run --locked --bin InvestmentAtlas -- --ui-audit ./audit-output standard
cargo run --locked --bin InvestmentAtlas -- --ui-audit ./audit-output precise --compare ./previous/InvestmentAtlas-UI-Audit.zip
cargo run --locked --bin InvestmentAtlas -- --ui-audit-resume ./audit-output ./previous/paused-audit.zip
cargo build --locked --example verify_rich_report
node scripts/audit-web.cjs ./audit-web-output
```

소스 ZIP에서 빌드할 때는 알려진 소스 커밋을 `ATLAS_BUILD_COMMIT`에 지정할 수 있습니다. 네이티브 캡처에는 창 관리자와 앱 크기를 지원하는 디스플레이가 필요합니다. Chromium 경로는 Playwright 또는 환경 변수 `PLAYWRIGHT_PATH`, 설치한 브라우저는 `CHROMIUM`으로 지정할 수 있습니다. Chromium 실행은 보고서 렌더러, 표, 그래프, 계산기, 목차·검색, 반응형 크기와 PDF를 검토하고 별도 폴더에 기록합니다.

## 검토 범위와 개인정보

별도 프로세스는 평소 데이터 폴더를 열기 전에 분기하여 일회용 SQLite에 고정된 합성 종목, 투자 기록, 리포트와 PDF를 만듭니다. 실제 클립보드, 드롭한 파일, 외부 데이터 조회를 사용하지 않습니다. 앱은 합성 입력을 egui로 전달합니다. 외부 AI 업로드는 사용자가 직접 합니다.

네이티브 캡처는 앱 렌더러의 프레임버퍼입니다. OS 창 테두리와 파일 선택 대화상자, OS 클립보드, Windows WebView2는 별도로 검증해야 합니다. Windows에서 실행하는 네이티브 감사도 본문을 안전한 네이티브 경로로 열고, 대화형 HTML은 Chromium 경로가 검증합니다. 페인트 구조는 화면에 보이는 텍스트와 등록된 컨트롤을 기록합니다. 등록한 스크롤 목록의 세로 잘림은 구조의 `scroll_viewport`에 기록합니다. 접근 영역을 벗어난 컨트롤은 `control_outside_clip` 후보로 표시합니다. 자동 구조에서 다루지 않는 영역은 원본 화면과 조작 결과에서 확인할 수 있습니다.

자동 목록은 앱의 화면 등록 목록을 따릅니다. 새 상호작용은 `src/ui_audit/plan.rs`의 시나리오에 추가합니다. 합성이 아닌 계정, 경로, 토큰, 투자 자료를 픽스처로 추가하지 마세요. 비교는 다시 실행해도 의미가 같은 시나리오 식별자와 PNG 크기가 일치하는 캡처를 사용합니다. ZIP은 사용 가능한지와 무결성을 확인한 후 공개됩니다.
