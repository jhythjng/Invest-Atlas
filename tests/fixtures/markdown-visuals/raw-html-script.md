# T

<div id="main" style="width:600px;height:400px;"></div>
<script>
  var myChart = echarts.init(document.getElementById('main'));
  myChart.setOption({ xAxis: { data: ['A','B'] }, yAxis: {}, series: [{ type: 'bar', data: [1, 2] }] });
</script>
