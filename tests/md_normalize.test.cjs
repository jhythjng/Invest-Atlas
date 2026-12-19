const assert = require("node:assert/strict");
const test = require("node:test");
const n = require("../assets/rich-report/md-normalize.js");

test("fence names people and AI use map to one renderer", () => {
  assert.equal(n.fenceKind("ECharts"), "echarts");
  assert.equal(n.fenceKind("echart title=\"매출\""), "echarts");
  assert.equal(n.fenceKind("echarts:sales"), "echarts");
  assert.equal(n.fenceKind("chart.js"), "chartjs");
  assert.equal(n.fenceKind("tex"), "math");
  assert.equal(n.fenceKind("katex"), "math");
  assert.equal(n.fenceKind("graphviz"), "dot");
  assert.equal(n.fenceKind("mmd"), "mermaid");
});

test("a whole report pasted in one markdown fence reads as the report", () => {
  const inner = "# 보고서\n\n```echarts\n{}\n```\n";
  assert.equal(n.unwrapDocument("```markdown\n" + inner + "```\n"), inner);
  assert.equal(n.unwrapDocument("````md\n" + inner + "````"), inner);
  const notWhole = "```markdown\n# a\n```\n\n뒤에 본문";
  assert.equal(n.unwrapDocument(notWhole), notWhole);
});

test("lenient JSON accepts comments, trailing commas, quotes and Python literals", () => {
  assert.deepEqual(n.parseLenient("{a: 'x', b: [1, 2,], // c\n}"), {a: "x", b: [1, 2]});
  assert.deepEqual(n.parseLenient("{'ok': True, 'none': None, 'no': False}"), {ok: true, none: null, no: false});
  assert.deepEqual(n.parseLenient("{\"v\": [Infinity, undefined, -Infinity]}"), {v: [null, null, null]});
  assert.deepEqual(n.parseLenient("{\u201ca\u201d: \u201cb\u201d}"), {a: "b"});
  assert.equal(n.parseLenient("{a: ("), undefined);
});

test("several chart objects in one block split into charts", () => {
  assert.equal(n.splitChartObjects('{"series":[]}\n\n{"series":[]}').length, 2);
  assert.equal(n.splitChartObjects('[{"series":[]},{"series":[]}]').length, 2);
  assert.equal(n.splitChartObjects('{"series":[]}'), null);
});

test("CSV, TSV and Markdown tables become charts, with a kind word", () => {
  const csv = n.tableChart("분기,매출,이익\n1Q,10,2\n2Q,\"1,200\",3");
  assert.deepEqual(csv.xAxis.data, ["1Q", "2Q"]);
  assert.deepEqual(csv.series.map(s => s.name), ["매출", "이익"]);
  assert.deepEqual(csv.series[0].data, [10, 1200]);
  const md = n.tableChart("| 연도 | 값 |\n|---|---|\n| 2023 | 5% |\n| 2024 | 7% |", "line");
  assert.equal(md.series[0].type, "line");
  assert.deepEqual(md.series[0].data, [5, 7]);
  const pie = n.tableChart("A\t60\nB\t40", "pie title=\"비중\"");
  assert.equal(pie.series[0].type, "pie");
  assert.equal(n.tableChart("그냥 문장입니다"), null);
});

test("YAML chart specs parse maps, lists and flow values", () => {
  assert.deepEqual(n.parseYaml("type: bar\ntitle: 매출\nlabels: [1Q, 2Q]\ndata:\n  - 1\n  - 2\n"),
    {type: "bar", title: "매출", labels: ["1Q", "2Q"], data: [1, 2]});
});

test("Mermaid config is dropped and labels with brackets are quoted", () => {
  assert.equal(n.mermaidSource("%%{init: {'theme':'dark'}}%%\nflowchart LR\nA-->B").trim(), "flowchart LR\nA-->B");
  const fixed = n.quoteMermaidLabels("flowchart LR\nA[매출 (억원)] --> B((원))\nC[(DB)]");
  assert.match(fixed, /A\["매출 \(억원\)"\]/);
  assert.match(fixed, /B\(\(원\)\)/);
  assert.match(fixed, /C\[\(DB\)\]/);
  const quadrant = n.quoteMermaidLabels("quadrantChart\ntitle 시장 지도\nx-axis 낮음 --> 높음\nA사: [0.3, 0.6]");
  assert.match(quadrant, /title 시장 지도/);
  assert.match(quadrant, /"A사": \[0\.3, 0\.6\]/);
});

test("simple Graphviz becomes a Mermaid flowchart", () => {
  const out = n.dotToMermaid('digraph G { rankdir=LR; A [label="수요"]; A -> B -> C; B -> D [label="감소"]; }');
  assert.match(out, /^flowchart LR/);
  assert.match(out, /n1\["수요"\]/);
  assert.match(out, /n1 --> n2\n  n2 --> n3/);
  assert.match(out, /n2 -->\|"감소"\| n4/);
  assert.equal(n.dotToMermaid("not a graph"), null);
});

test("HTML chart pages yield their scripts and SVG, never run them", () => {
  const html = '<div id="c"></div><script src="https://cdn/echarts.js"></script><script>chart.setOption({series:[]})</script>';
  assert.deepEqual(n.htmlChartScripts(html), ["chart.setOption({series:[]})"]);
  assert.match(n.htmlSvg("<svg viewBox=\"0 0 1 1\"><rect/></svg>\n"), /^<svg/);
  assert.equal(n.htmlSvg("<p>x</p><svg></svg>"), null);
  assert.ok(n.mathEnvironmentStart.test("\\begin{equation}"));
  assert.ok(!n.mathEnvironmentStart.test("\\begin{document}"));
});

test("Mermaid xychart becomes a chart with its title, axes and series", () => {
  const option = n.xychartOption('xychart-beta\n  title "주당순이익 EPS (원)"\n  x-axis ["2026E", "위약금 제외", "2027E"]\n  y-axis "원" 0 --> 6000\n  bar [4783, 4048, 5010]\n  line [4783, 4048, 5010]');
  assert.equal(option.title.text, "주당순이익 EPS (원)");
  assert.deepEqual(option.xAxis.data, ["2026E", "위약금 제외", "2027E"]);
  assert.deepEqual([option.yAxis.name, option.yAxis.min, option.yAxis.max], ["원", 0, 6000]);
  assert.deepEqual(option.series.map(s => s.type), ["bar", "line"]);
  const horizontal = n.xychartOption('xychart-beta horizontal\n  x-axis [a, b]\n  bar "매출" [1, 2.5]');
  assert.equal(horizontal.yAxis.type, "category");
  assert.equal(horizontal.series[0].name, "매출");
  assert.equal(n.xychartOption("flowchart LR\nA-->B"), null);
  assert.equal(n.xychartOption("xychart-beta\n  bar [1, 둘]"), null);
});
