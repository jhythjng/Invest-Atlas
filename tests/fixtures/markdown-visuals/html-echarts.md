# T

```html
<div id="main" style="width:600px;height:400px;"></div>
<script src="https://cdn.jsdelivr.net/npm/echarts@5/dist/echarts.min.js"></script>
<script>
  var myChart = echarts.init(document.getElementById('main'));
  myChart.setOption({
    xAxis: { type: 'category', data: ['A','B','C'] },
    yAxis: { type: 'value' },
    series: [{ type: 'line', data: [1, 2, 3] }]
  });
</script>
```
