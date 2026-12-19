# 반도체 소재 · 증설과 수급 점검

가상 데이터를 사용한 산업 리포트입니다.[^source-note] 출하량과 이익률의 추세를 비교하고 증설이 투자 가치에 미치는 영향을 검토합니다.

## 실적 추세

```echarts
{
  "title": {"text": "출하량과 영업이익률"},
  "xAxis": {"type": "category", "data": ["1분기", "2분기", "3분기", "4분기"]},
  "yAxis": [{"type": "value", "name": "출하량 (만 개)"}, {"type": "value", "name": "이익률 (%)", "position": "right"}],
  "series": [
    {"name": "출하량", "type": "bar", "data": [30, 36, 43, 45], "itemStyle": {"borderRadius": [5, 5, 0, 0]}},
    {"name": "영업이익률", "type": "line", "yAxisIndex": 1, "data": [11, 13, 12, 15], "smooth": true}
  ]
}
```

## 산업 구조

```mermaid
flowchart LR
  A["원료 조달"] --> B["소재 가공"]
  B --> C["품질 인증"]
  C --> D["고객사 납품"]
  D --> E["최종 수요"]
```

## 적정 가치 시나리오

적정 가치는 주당순이익 $EPS$와 목표 배수 $PER$의 곱으로 계산합니다.

$$
\text{Fair value} = EPS \times PER
$$

```calculator
{
  "title": "주가 민감도",
  "variables": {
    "eps": {"label": "주당순이익", "unit": "원", "min": 1000, "max": 8000, "step": 100, "value": 4300},
    "per": {"label": "목표 PER", "unit": "배", "min": 4, "max": 24, "step": 0.5, "value": 12},
    "price": {"label": "현재 가격", "unit": "원", "min": 10000, "max": 80000, "step": 500, "value": 46500}
  },
  "outputs": [
    {"label": "적정 가치", "expression": "eps * per", "unit": "원", "digits": 0},
    {"label": "상승 여력", "expression": "100 * (eps * per / price - 1)", "unit": "%", "digits": 1}
  ]
}
```

| 추적 지표 | 검토 주기 | 판단 조건 |
| --- | --- | --- |
| 채널 재고 | 월간 | 2개월 연속 증가 시 출하 가정 수정 |
| 계약 가격 | 분기 | 예상 대비 5% 이상 하락 시 이익률 재평가 |

[^source-note]: 가상 수치의 참고 위치는 예시 원문 4쪽입니다.
