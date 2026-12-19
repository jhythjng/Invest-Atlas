# Studio 0.16.0 체크포인트

## 변경 파일

- `scripts/update-echarts-options.py`, `assets/rich-report/chart.schema.json`에 ECharts 문서 기반 옵션 목록을 추가했습니다.
- `assets/rich-report/chart-compat.js`, `index.html`, `report.js`, `report.css`에서 내장·독립 리포트 공통 검증, 템플릿, 진단, 도구 모음과 호환 옵션을 연결했습니다.
- `tests/fixtures/echarts-compat.json`, `tests/echarts_compat.test.cjs`, `scripts/verify-rich-report.cjs`에 공식 예제 기반 데이터와 합성 복합 차트를 추가했습니다.
- `Cargo.toml`, `Cargo.lock`, `assets/app.rc`에서 제품 버전을 0.16.0으로 갱신했습니다.

## 검증

- `node --test tests/echarts_compat.test.cjs` 14개 통과
- `cargo test --locked` 106개 통과와 5개 기본 제외
- `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo run --locked --example verify_legacy -- <복사한 0.2.0 검증 데이터 경로>` 통과
- `scripts/verify-rich-report.cjs`의 Chromium 템플릿, 복합 차트, 반응형, PNG·SVG, PDF, 자동 저장, 장문 지연 렌더링 검사 통과
- `scripts/build-windows-cross.sh`와 PE·내장 자산 검사 통과

[원시 로그](../workstation/verification-0.16.0) · [캡처](../../workstation/screens-0.16.0)

## 남은 검증

- Windows x64 장치에서 WebView2 내부 차트 표시, 툴팁과 앱 자체 PDF 저장을 확인해야 합니다.
- 레오폴드 투자자 서한 분석 원문이 확보되면 해당 복합 차트 원본으로 재현할 수 있습니다. 이번 호환성 테스트의 투자 서한 수치는 합성 데이터입니다.
