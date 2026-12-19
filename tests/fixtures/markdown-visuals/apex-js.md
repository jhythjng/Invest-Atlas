# T

```javascript
var options = {
  chart: { type: 'bar', height: 350 },
  series: [{ name: '매출', data: [30, 40, 45] }],
  xaxis: { categories: ['2022', '2023', '2024'] }
};
var chart = new ApexCharts(document.querySelector("#chart"), options);
chart.render();
```
