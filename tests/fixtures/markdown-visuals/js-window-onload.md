# T

```js
window.onload = function () {
  const el = document.getElementById('c');
  const chart = echarts.init(el);
  const data = [5, 20, 36];
  chart.setOption({ xAxis: { data: ['a', 'b', 'c'] }, yAxis: {}, series: [{ type: 'bar', data }] });
};
```
