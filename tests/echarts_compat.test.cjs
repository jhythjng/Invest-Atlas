const assert = require("node:assert/strict");
const test = require("node:test");
const {parseChartJson, validateChartOptions} = require("../assets/rich-report/chart-compat.js");
const schema = require("../assets/rich-report/chart.schema.json");
const fixtures = require("./fixtures/echarts-compat.json");

const line = {type:"line", data:[3, 6, 9]};
const from = option => validateChartOptions(JSON.stringify(option), schema);

for (const {id, option} of fixtures) {
  test(id + " retains the documented chart and data structure", () => {
    const result = from(option);
    const rendered = result.options.baseOption ?? result.options;
    const original = option.baseOption ?? option;
    assert.equal(rendered.series.length, original.series.length);
    assert.deepEqual(rendered.series.map(item => item.type), original.series.map(item => item.type));
    assert.deepEqual(rendered.dataset?.source, original.dataset?.source);
    assert.ok(result.warnings.every(item => item.reason.includes("HTML 서식")), result.warnings.map(item=>item.path).join(","));
  });
}

test("all five formatter templates are preserved as strings in their applicable components", () => {
  const result = from({
    tooltip:{formatter:"{b}: {c}억 달러 ({d}%)"},
    yAxis:{axisLabel:{formatter:"{value}%"},axisLine:{onZero:false,onZeroAxisIndex:0}},
    series:[
      {...line,label:{formatter:"{c}배"}},
      {...line,label:{formatter:"{c}/10"}},
      {...line,label:{formatter:"${c}"}}
    ]
  });
  assert.equal(result.options.tooltip.formatter, "{b}: {c}억 달러 ({d}%)");
  assert.equal(result.options.tooltip.renderMode, "richText");
  assert.equal(result.options.yAxis.axisLabel.formatter, "{value}%");
  assert.deepEqual(result.options.yAxis.axisLine,{onZero:false,onZeroAxisIndex:0});
  assert.deepEqual(result.options.series.map(series => series.label.formatter), ["{c}배", "{c}/10", "${c}"]);
});

test("compatibility keeps marker endpoints, linked axes, graphics, animation and media", () => {
  const {options} = from(fixtures.find(item => item.id === "letter-composite").option);
  const root = options.baseOption;
  assert.deepEqual(root.axisPointer.link, [{xAxisIndex:"all"}]);
  assert.deepEqual(root.series[2].markLine.data, [{name:"기준선", yAxis:25}, {name:"평균선",type:"average",valueDim:"성장률"}]);
  assert.equal(root.series[2].markArea.data[0][1].xAxis, "2026");
  assert.equal(root.series[2].markPoint.data[0].type, "max");
  assert.equal(root.graphic.elements[0].style.text, "SCENARIO");
  assert.equal(root.animation, true);
  assert.equal(options.media[0].query.maxWidth, 560);
});

test("HTML becomes text and supported SVG rich styles are retained", () => {
  const {options, warnings} = from({
    series:line, tooltip:{renderMode:"html", formatter:"<b>{b}</b><br><img src='https://invalid.test/a'>{value}"},
    xAxis:{axisLabel:{formatter:"{unit|{value}}",rich:{unit:{fontWeight:"bold",color:"#607a96"}}}}
  });
  assert.equal(options.tooltip.formatter, "{b}\n{value}");
  assert.equal(options.tooltip.renderMode, "richText");
  assert.equal(options.xAxis.axisLabel.rich.unit.fontWeight,"bold");
  assert.deepEqual(warnings.map(item => item.path), ["JSON.tooltip.formatter","JSON.tooltip.renderMode"]);
});

test("unknown optional styling is omitted with its precise path and saved source remains available", () => {
  const option = {title:{text:"Known",atlasUnlistedStyle:"soft"}, series:line, chartHint:true};
  const raw = JSON.stringify(option);
  const result = validateChartOptions(raw,schema);
  assert.equal(result.options.title.text, "Known");
  assert.equal(result.options.title.atlasUnlistedStyle, undefined);
  assert.equal(result.options.chartHint, undefined);
  assert.deepEqual(result.warnings.map(item => item.path),["JSON.title.atlasUnlistedStyle","JSON.chartHint"]);
  assert.deepEqual(parseChartJson(raw), option);
});

test("safe time templates and dataset transforms do not reinterpret business column names", () => {
  const result = from({
    series:[{type:"line",encode:{x:"formatter",y:"onClick"},datasetIndex:1}],
    xAxis:{type:"time",axisLabel:{formatter:{year:"{yyyy}",month:["{MMM}","{MM}"],inherit:true}}},
    dataset:[{source:[{formatter:"2024-01-01",onClick:8}]},{transform:{type:"filter",config:{dimension:"onClick",">":5}}}]
  });
  assert.equal(result.options.xAxis.axisLabel.formatter.year,"{yyyy}");
  assert.deepEqual(result.options.dataset[0].source,[{formatter:"2024-01-01",onClick:8}]);
  assert.equal(result.options.dataset[1].transform.config[">"],5);
});

test("unsafe URL options are discarded and harmless gradients are retained", () => {
  const result = from({title:{text:"Example",link:"https://invalid.test"},
    series:{...line,symbol:"image://https://invalid.test/a",itemStyle:{color:{type:"linear",colorStops:[{offset:0,color:"#315efb"}]}}}});
  assert.equal(result.options.title.link,undefined);
  assert.equal(result.options.series.symbol,undefined);
  assert.equal(result.options.series.itemStyle.color.type,"linear");
  assert.deepEqual(result.warnings.map(item=>item.path),["JSON.title.link","JSON.series.symbol"]);
});

test("JSON written loosely by people and AI still parses, and the source stays unchanged", () => {
  const loose = `{
    // 분기 매출
    title: {text: '매출'},
    "xAxis": {"data": ["1Q", "2Q",],},   /* trailing commas */
    "yAxis": {},
    "series": [{"type": "bar", "data": [1, NaN, +3, 1e2,]}],
  }`;
  const result = validateChartOptions(loose, schema);
  assert.equal(result.options.title.text, "매출");
  assert.deepEqual(result.options.series[0].data, [1, null, 3, 100]);
  const quoted = '{\u201cseries\u201d: [{\u201ctype\u201d: \u201cline\u201d, \u201cdata\u201d: [1, 2]}]}';
  assert.deepEqual(validateChartOptions(quoted, schema).options.series[0].data, [1, 2]);
});

test("invalid JSON, executable formatters, callbacks, prototype keys and transforms fail at a precise location", () => {
  for (const raw of ['{"series":}', '{"series":{"type":"bar","data":[1 2]}}', '{"tooltip":{"formatter": () => 1}}']) {
    assert.throws(() => validateChartOptions(raw,schema), /JSON.*문법/);
  }
  for (const value of ["function(v){return v}", "(v) => v", "async v => v", "eval('0')", "new Function('return 1')"]) {
    assert.throws(() => from({series:line,tooltip:{formatter:value}}), /JSON\.tooltip\.formatter.*문자열 템플릿/);
  }
  assert.throws(() => from({series:line, graphic:{elements:[{type:"text",onclick:"function(){}"}]}}), /JSON\.graphic\.elements\[0\]\.onclick/);
  assert.throws(() => from({series:line, graphic:{elements:[{type:"text",onMouseWheel:"function(){}"}]}}), /JSON\.graphic\.elements\[0\]\.onMouseWheel/);
  assert.throws(() => validateChartOptions('{"series":{"type":"bar","data":[1]},"__proto__":{}}',schema), /JSON\.__proto__/);
  assert.throws(() => from({series:line,dataset:{transform:{type:"nonlocal"}}}), /JSON\.dataset\.transform\.type/);
  assert.throws(() => from({series:{...line,data:{x:[1]}}}), /JSON\.series\.data.*dataset\.source/);
});
