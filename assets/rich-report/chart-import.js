"use strict";

const chartFenceNames = new Set(["echarts", "chart", "chartjs", "chart-js", "plotly", "vega", "vega-lite"]);
const simpleChartKinds = new Set(["line", "bar", "pie", "doughnut", "scatter", "area", "radar", "polarArea", "bubble"]);
const chartAliases = new Map([["column","bar"],["donut","doughnut"],["point","scatter"],["circle","scatter"],
  ["polararea","polarArea"],["polar","polarArea"],["spline","line"],["areaspline","area"],["horizontalBar","bar"],["rangeBar","bar"]]);
const chartKind = name => chartAliases.get(name) ?? name;
const chartObject = value => value !== null && typeof value === "object" && !Array.isArray(value);

function importedChart(raw, kind, allowLiteral, words = "") {
  if (raw.length > 1024 * 1024) return null;
  let source;
  let removed = [];
  try {
    source = parseChartJson(raw);
  } catch {
    // The parser only reads literal data. Statements, function bodies and
    // expressions are never executed, even if a block is labeled JavaScript.
    if (!allowLiteral || raw.length > 256 * 1024) return null;
    const decoded = window.acorn ? chartLiterals(raw) : null;
    if (decoded) ({source, removed} = decoded);
    else {
      // Chart settings written as YAML, or the numbers as a table.
      const yaml = /^\s*[\w"'-]+\s*:/m.test(raw) && !/[{};]\s*$/.test(raw.trim()) ? parseYaml(raw) : undefined;
      if (chartObject(yaml)) source = yaml;
      else {
        const table = chartFenceNames.has(kind) ? tableChart(raw, words) : null;
        return table ? {option:table, removed:[]} : null;
      }
    }
  }
  if (!chartObject(source)) return null;

  try {
    let option;
    if (isApexChart(source)) option = apexChart(source);
    else {
      const wrapped = [source.option, source.echarts, source.options?.echarts, source.chart, source.config, source.figure, source.spec]
        .find(chartObject);
      const input = wrapped ?? source;
      const valueSeries = Array.isArray(input.series) && input.series.length > 0 &&
        input.series.every(series => Array.isArray(series?.values));
      if (isApexChart(input)) {
        option = apexChart(input);
      } else if (valueSeries && simpleChartKinds.has(chartKind(input.type))) {
        option = chartJsOption(input);
      } else if (input.series || input.baseOption || Array.isArray(input.options)) {
        option = normalizeECharts(input);
      } else if (input.encoding && input.mark) {
        option = vegaLiteChart(input);
      } else if (kind === "plotly" || Array.isArray(input.data) && input.data.some(isPlotlyTrace)) {
        option = plotlyChart(input);
      } else {
        option = chartJsOption(input);
      }
    }
    return option ? {option, removed} : null;
  } catch {
    return null;
  }
}

// ApexCharts options keep the chart type under `chart` and the series as
// `{name, data}` objects.
function isApexChart(input) {
  return chartObject(input) && chartObject(input.chart) && typeof input.chart.type === "string" &&
    Array.isArray(input.series) && !input.series.some(item => chartObject(item) && typeof item.type === "string" && item.type !== input.chart.type && !simpleChartKinds.has(chartKind(item.type)));
}

function apexChart(input) {
  const type = chartKind(input.chart.type);
  const labels = input.xaxis?.categories ?? input.labels;
  const title = typeof input.title === "string" ? input.title : input.title?.text;
  if (type === "pie" || type === "doughnut" || type === "radialBar") {
    const values = input.series.every(Number.isFinite) ? input.series : null;
    if (!values) return null;
    return chartJsOption({type:type === "radialBar" ? "doughnut" : type, title, labels, data:{labels, datasets:[{data:values}]}});
  }
  const datasets = input.series.map(item => chartObject(item) ? {label:item.name, type:item.type, data:item.data} : null);
  if (datasets.some(item => !item || !Array.isArray(item.data))) return null;
  // Points written as {x, y} carry their own labels.
  const points = datasets[0].data;
  const pointLabels = !labels && points.every(point => chartObject(point) && "x" in point) ? points.map(point => String(point.x)) : null;
  const data = pointLabels ? datasets.map(item => ({...item, data:item.data.map(point => chartObject(point) ? point.y : point)})) : datasets;
  const horizontal = type === "bar" && input.plotOptions?.bar?.horizontal === true;
  const stacked = input.chart.stacked === true;
  return chartJsOption({type, title, labels:labels ?? pointLabels, datasets:data,
    options:{indexAxis:horizontal ? "y" : "x", ...(stacked ? {scales:{x:{stacked:true}, y:{stacked:true}}} : {})}});
}

// Reads the literal chart data out of JavaScript as assistants write it: a
// whole snippet with `echarts.init`, `setOption`, `new Chart(...)`,
// `Plotly.newPlot(...)`, `vegaEmbed(...)` or `new ApexCharts(...)`, with the
// data in variables declared before. Nothing is run.
function chartLiterals(raw) {
  const text = raw.trim().replace(/^export\s+default\s+/, "").replace(/^<script[^>]*>|<\/script>\s*$/gi, "");
  let program;
  try {
    if (text.startsWith("{")) {
      const node = window.acorn.parseExpressionAt(text, 0, {ecmaVersion:2022});
      if (/^\s*;?\s*$/.test(text.slice(node.end))) program = {type:"Program", body:[{type:"ExpressionStatement", expression:node}]};
    }
    program ??= window.acorn.parse(text, {ecmaVersion:2022, sourceType:"script", allowReturnOutsideFunction:true});
  } catch {
    try { program = window.acorn.parse(text, {ecmaVersion:2022, sourceType:"module"}); }
    catch { return null; }
  }

  // Names bound to data anywhere in the snippet, latest assignment last.
  const scope = new Map();
  const calls = [];
  let visited = 0;
  (function walk(node) {
    if (!node || typeof node.type !== "string" || ++visited > 200000) return;
    if (node.type === "VariableDeclarator" && node.id?.type === "Identifier" && node.init) scope.set(node.id.name, node.init);
    if (node.type === "AssignmentExpression" && node.operator === "=") {
      if (node.left.type === "Identifier") scope.set(node.left.name, node.right);
      else if (node.left.type === "MemberExpression" && !node.left.computed && node.left.property.name === "option") scope.set("option", node.right);
    }
    if (node.type === "CallExpression" || node.type === "NewExpression") calls.push(node);
    for (const key of Object.keys(node)) {
      if (key === "loc" || key === "range") continue;
      const value = node[key];
      if (Array.isArray(value)) value.forEach(walk);
      else if (value && typeof value.type === "string") walk(value);
    }
  })(program);

  const name = callee => callee?.type === "Identifier" ? callee.name :
    callee?.type === "MemberExpression" && !callee.computed ? (name(callee.object) ?? "") + "." + callee.property.name : null;
  let node;
  for (const call of calls) {
    const callee = name(call.callee) ?? "";
    const args = call.arguments;
    if (/(?:^|\.)setOption$/.test(callee) && args.length >= 1) node = args[0];
    else if (call.type === "NewExpression" && /(?:^|\.)Chart$/.test(callee) && args.length >= 2) node = args[1];
    else if (call.type === "NewExpression" && /(?:^|\.)ApexCharts$/.test(callee) && args.length >= 2) node = args[1];
    else if (/^Plotly\.(?:newPlot|react|plot)$/.test(callee) && args.length >= 2) {
      node = args[1].type === "ObjectExpression" && !args[2] ? args[1] : {type:"PlotlyLiteral", args:args.slice(1, 3)};
    } else if (/(?:^|\.)vegaEmbed$/.test(callee) && args.length >= 2) node = args[1];
    if (node) break;
  }
  if (!node) {
    const body = program.body;
    if (body.length === 1 && body[0].type === "ExpressionStatement") node = body[0].expression;
    else if (body.length === 1 && body[0].type === "VariableDeclaration" && body[0].declarations.length === 1) node = body[0].declarations[0].init;
    else node = scope.get("option") ?? scope.get("options") ?? scope.get("config") ?? scope.get("spec") ?? scope.get("chartOptions");
    if (node?.type === "AssignmentExpression") node = node.right;
  }
  if (!node) return null;

  const removed = [];
  let count = 0;
  const resolving = new Set();
  const unknown = Symbol("unknown");
  function resolve(identifier, path, depth) {
    if (resolving.has(identifier) || !scope.has(identifier)) return unknown;
    resolving.add(identifier);
    try { return extract(scope.get(identifier), path, depth + 1); }
    finally { resolving.delete(identifier); }
  }
  function extract(value, path, depth) {
    if (!value || ++count > 150000 || depth > 40) throw new Error("차트 데이터 범위를 벗어났습니다.");
    if (value.type === "Literal" && (value.value === null ||
        ["string", "boolean"].includes(typeof value.value) || Number.isFinite(value.value))) return value.value;
    if (value.type === "TemplateLiteral" && !value.expressions.length) return value.quasis[0].value.cooked;
    if (value.type === "UnaryExpression" && ["+", "-"].includes(value.operator) &&
        value.argument.type === "Literal" && Number.isFinite(value.argument.value)) {
      return value.operator === "-" ? -value.argument.value : value.argument.value;
    }
    if (value.type === "Identifier") {
      if (value.name === "undefined" || value.name === "NaN") return null;
      return resolve(value.name, path, depth);
    }
    if (value.type === "AssignmentExpression") return extract(value.right, path, depth + 1);
    if (value.type === "ArrayExpression") {
      return value.elements.map((item, index) => {
        if (!item || item.type === "SpreadElement") return null;
        const result = extract(item, path + "[" + index + "]", depth + 1);
        return result === unknown ? null : result;
      });
    }
    if (value.type === "PlotlyLiteral") {
      const data = extract(value.args[0], path + ".data", depth + 1);
      const layout = value.args[1] ? extract(value.args[1], path + ".layout", depth + 1) : {};
      return {data:data === unknown ? [] : data, layout:layout === unknown ? {} : layout};
    }
    if (value.type === "ObjectExpression") {
      const result = Object.create(null);
      for (const property of value.properties) {
        if (property.type === "SpreadElement") {
          const spread = extract(property.argument, path, depth + 1);
          if (chartObject(spread)) Object.assign(result, spread);
          continue;
        }
        if (property.type !== "Property" || property.computed) continue;
        const key = property.key.type === "Identifier" ? property.key.name : String(property.key.value);
        if (forbiddenKeys.has(key)) throw new Error("예약된 속성입니다.");
        const child = optionPath(path, key);
        if (property.kind !== "init" || property.method || isCallbackKey(key) ||
            ["FunctionExpression", "ArrowFunctionExpression"].includes(property.value.type) ||
            (["formatter", "valueFormatter", "callback", "callbacks"].includes(key) && property.value.type === "ObjectExpression")) {
          removed.push(child);
          continue;
        }
        const item = extract(property.shorthand ? {type:"Identifier", name:key} : property.value, child, depth + 1);
        if (item === unknown) { removed.push(child); continue; }
        result[key] = item;
      }
      return result;
    }
    return unknown;
  }
  try {
    const source = extract(node, "JSON", 0);
    return source === unknown ? null : {source, removed};
  }
  catch { return null; }
}

function normalizeECharts(option) {
  const rootType = chartKind(option.type ?? option.chartType);
  const normalize = stage => {
    if (!chartObject(stage)) return stage;
    const adjust = series => {
      if (!chartObject(series)) return series;
      const type = chartKind(series.type ?? rootType);
      if (!type) return series;
      if (type === "doughnut") return {...series,type:"pie",radius:series.radius ?? ["40%", "70%"]};
      if (type === "area") return {...series,type:"line",areaStyle:series.areaStyle ?? {}};
      return type===series.type ? series : {...series,type};
    };
    const title = typeof stage.title === "string" ? {text:stage.title} : stage.title;
    const series = Array.isArray(stage.series) ? stage.series.map(adjust) : adjust(stage.series);
    const xAxis = !stage.xAxis && Array.isArray(stage.labels ?? stage.categories)
      ? {type:"category",data:stage.labels ?? stage.categories} : stage.xAxis;
    return {...stage,title,series,xAxis};
  };
  const result = normalize(option);
  if (option.baseOption) result.baseOption = normalize(option.baseOption);
  if (Array.isArray(option.options)) result.options = option.options.map(normalize);
  return result;
}

function chartJsOption(input) {
  const type = chartKind(input.type ?? input.chartType ?? input.chart_type);
  if (!simpleChartKinds.has(type)) return null;
  const data = input.data;
  const labels = data?.labels ?? input.labels ?? input.categories;
  const datasets = data?.datasets ?? input.datasets ?? input.series ??
    (Array.isArray(input.values ?? data) ? [{label:input.name, data:input.values ?? data}] : null);
  if (!Array.isArray(datasets) || !datasets.length || datasets.some(d => !Array.isArray(d?.data ?? d?.values))) return null;
  const plugins = input.options?.plugins;
  const titleText = plugins?.title?.text ?? input.options?.title?.text;
  const title = typeof input.title === "string" ? input.title : input.title?.text ?? (Array.isArray(titleText) ? titleText.join(" ") : titleText);
  const horizontal = (type === "bar" && input.options?.indexAxis === "y") || input.type === "horizontalBar";
  const name = dataset => typeof (dataset.label ?? dataset.name) === "string" ? dataset.label ?? dataset.name : "";
  const points = dataset => dataset.data ?? dataset.values;

  if (type === "radar") {
    const values = datasets.flatMap(points).filter(Number.isFinite);
    const max = values.length ? Math.max(...values) : 1;
    return {...(title ? {title:{text:title}} : {}),
      radar:{indicator:(labels ?? points(datasets[0]).map((_, i) => String(i + 1))).map(label => ({name:String(label), max:max * 1.1}))},
      series:[{type:"radar", data:datasets.map(dataset => ({name:name(dataset), value:points(dataset)}))}]};
  }
  if (type === "polarArea") {
    return {...(title ? {title:{text:title}} : {}), series:[{type:"pie", roseType:"area", name:name(datasets[0]),
      data:points(datasets[0]).map((value, i) => ({name:String(labels?.[i] ?? i + 1), value}))}]};
  }

  // Data sets on a second value axis (Chart.js `yAxisID`).
  const axisIds = [...new Set(datasets.map(dataset => dataset.yAxisID ?? dataset.yAxisId ?? "y"))];
  const scales = input.options?.scales ?? {};
  const stacked = Boolean(scales.x?.stacked || scales.y?.stacked || scales.xAxes?.[0]?.stacked || scales.yAxes?.[0]?.stacked);
  const series = datasets.map(dataset => {
    const declared = chartKind(dataset.type);
    const kind = simpleChartKinds.has(declared) ? declared : type;
    const pie = kind === "pie" || kind === "doughnut";
    const line = kind === "area";
    const values = points(dataset);
    const data = pie ? values.map((value,i) => chartObject(value) ? value : {name:String(labels?.[i] ?? i+1),value}) :
      kind === "scatter" || kind === "bubble" ? values.map(point => Array.isArray(point) ? point :
        kind === "bubble" ? [point?.x ?? null, point?.y ?? null, point?.r ?? 6] : [point?.x ?? null,point?.y ?? null]) :
      values.map(point => chartObject(point) && "y" in point ? point.y : point);
    const axis = axisIds.indexOf(dataset.yAxisID ?? dataset.yAxisId ?? "y");
    return {
      type:pie ? "pie" : line ? "line" : kind === "bubble" ? "scatter" : kind,
      name:name(dataset),
      data,
      ...(kind === "doughnut" ? {radius:["40%","70%"]} : {}),
      ...(line || dataset.fill === true || dataset.fill === "origin" ? {areaStyle:{}} : {}),
      ...(stacked && !pie ? {stack:"total"} : dataset.stack ? {stack:String(dataset.stack)} : {}),
      ...(axis > 0 && !horizontal ? {yAxisIndex:Math.min(axis, 1)} : {}),
    };
  });
  // Bubble sizes become each point's symbol size, the largest 60 px.
  for (const item of series) {
    if (type !== "bubble" || item.type !== "scatter") continue;
    const radii = item.data.map(point => Number(point?.[2])).filter(Number.isFinite);
    const largest = radii.length ? Math.max(...radii) : 0;
    item.data = item.data.map(point => ({value:[point[0], point[1]],
      symbolSize:largest > 0 && Number.isFinite(Number(point[2])) ? Math.max(6, Number(point[2]) * 60 / largest) : 12}));
  }
  const option = buildImportedOption(title, series, labels, horizontal, type === "scatter" || type === "bubble");
  // Room around the edge points, so large bubbles are not cut off.
  if (type === "bubble") for (const axis of [option.xAxis, option.yAxis]) Object.assign(axis, {scale:true, boundaryGap:["12%", "12%"]});
  if (axisIds.length > 1 && !horizontal && option.yAxis) option.yAxis = [option.yAxis, {type:"value"}];
  return option;
}

function isPlotlyTrace(trace) {
  return chartObject(trace) && (Array.isArray(trace.x) && Array.isArray(trace.y) || Array.isArray(trace.values));
}

function plotlyChart(input) {
  const traces = input.data ?? input.traces;
  if (!Array.isArray(traces) || !traces.length || !traces.every(isPlotlyTrace)) return null;
  const horizontal = traces.some(trace => trace.orientation === "h");
  const pieTypes = new Set(["pie", "doughnut"]);
  const cartesian = traces.filter(trace => !pieTypes.has(trace.type));
  if (cartesian.some(trace => (trace.orientation === "h") !== horizontal)) return null;
  const named = trace => horizontal ? trace.y : trace.x;
  const discrete = horizontal || cartesian.some(trace => named(trace)?.some(value => typeof value === "string") || trace.type === "bar");
  const labels = discrete ? [...new Set(cartesian.flatMap(trace => named(trace) ?? []).map(String))] : undefined;
  const series = [];
  for (const trace of traces) {
    if (pieTypes.has(trace.type)) {
      if (!Array.isArray(trace.values)) return null;
      const hole = Number.isFinite(trace.hole) && trace.hole > 0 && trace.hole < 1 ? trace.hole : 0;
      series.push({type:"pie",name:trace.name,data:trace.values.map((value,i)=>({name:String(trace.labels?.[i] ?? i+1),value})),
        ...(hole ? {radius:[Math.round(hole*70)+"%","70%"]} : {})});
      continue;
    }
    if (!["line","bar","scatter","scattergl",undefined].includes(trace.type) || !Array.isArray(trace.x) || !Array.isArray(trace.y)) return null;
    const type = trace.type === "bar" ? "bar" : trace.type === "line" || trace.mode?.includes("lines") ? "line" : "scatter";
    const value = horizontal ? trace.x : trace.y;
    const byLabel = discrete ? new Map(named(trace).map((label,i)=>[String(label),value[i] ?? null])) : null;
    const data = discrete ? labels.map(label=>byLabel.get(label) ?? null) :
      trace.x.map((x,index)=>[x,trace.y[index] ?? null]);
    series.push({type,name:trace.name,data,...(type === "bar" && input.layout?.barmode === "stack" ? {stack:"stack"} : {})});
  }
  return buildImportedOption(input.layout?.title?.text ?? input.layout?.title ?? input.title, series, labels, horizontal, !discrete);
}

function vegaLiteChart(input) {
  const rows = input.data?.values;
  const {x,y,color}=input.encoding ?? {};
  const type=chartKind(input.mark?.type ?? input.mark);
  if (!Array.isArray(rows) || !rows.length || !x || !y || !["bar","line","area","scatter","arc","pie"].includes(type) ||
      input.layer || input.facet || [x,y,color].filter(Boolean).some(field => field.bin || field.condition)) return null;
  const aggregates = new Set(["sum", "mean", "average", "count", "min", "max", "median"]);
  if ([x,y].some(field => field.aggregate && !aggregates.has(field.aggregate))) return null;
  const horizontal = type === "bar" && (x.type === "quantitative" || x.aggregate) && y.type !== "quantitative" && !y.aggregate;
  const category = horizontal ? y : x;
  const number = horizontal ? x : y;
  if (!category.field || (!number.field && number.aggregate !== "count")) return null;
  const continuous = !horizontal && x.type === "quantitative" && y.type === "quantitative" && !number.aggregate;
  const key = row => String(row?.[category.field] ?? "");
  const labels = continuous ? undefined : [...new Set(rows.map(key))];
  const groups = new Map();
  for (const row of rows) {
    if (!chartObject(row) || row[category.field] == null) return null;
    const value = number.aggregate === "count" ? 1 : row[number.field];
    if (typeof value !== "number") return null;
    const name = color?.field ? String(row[color.field] ?? "") : "";
    if (!groups.has(name)) groups.set(name,[]);
    groups.get(name).push([row[category.field],value]);
  }
  const combine = values => {
    if (!values.length) return null;
    switch (number.aggregate) {
      case "sum": case "count": return values.reduce((a, b) => a + b, 0);
      case "mean": case "average": return values.reduce((a, b) => a + b, 0) / values.length;
      case "min": return Math.min(...values);
      case "max": return Math.max(...values);
      case "median": {
        const sorted = [...values].sort((a, b) => a - b);
        const middle = sorted.length >> 1;
        return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
      }
      default: return values.at(-1);
    }
  };
  if (type === "arc" || type === "pie") {
    const theta = input.encoding.theta;
    const slice = input.encoding.color;
    if (!theta?.field || !slice?.field) return null;
    return buildImportedOption(input.title?.text ?? input.title, [{type:"pie", data:rows.map(row => ({name:String(row[slice.field]), value:row[theta.field]}))}]);
  }
  const series=[...groups].map(([name,values])=>{
    const byLabel = new Map();
    for (const [label, value] of values) byLabel.set(String(label), [...(byLabel.get(String(label)) ?? []), value]);
    const data=continuous ? values : labels.map(label=>combine(byLabel.get(label) ?? []));
    return {type:type === "area" ? "line" : type,name,data,...(type === "area" ? {areaStyle:{}} : {})};
  });
  return buildImportedOption(input.title?.text ?? input.title, series, labels, horizontal, continuous);
}

function buildImportedOption(title, series, labels, horizontal, continuous) {
  const option = {series,...(typeof title === "string" ? {title:{text:title}} : {})};
  if (series.some(item=>item.type!=="pie")) {
    const category = Array.isArray(labels) ? {type:"category",data:labels.map(String)} : {type:continuous?"value":"category"};
    option.xAxis = horizontal ? {type:"value"} : category;
    option.yAxis = horizontal ? category : {type:"value"};
  }
  return option;
}

function chartWithoutCallbacks(raw) {
  let source;
  try { source = parseChartJson(raw); } catch { return null; }
  const removed = [];
  function visit(value, path) {
    if (!value || typeof value !== "object") return;
    for (const [key, item] of Object.entries(value)) {
      const where = optionPath(path,key);
      const formatter = key === "formatter" || key === "valueFormatter";
      const timeTemplates = key === "formatter" && path.endsWith(".axisLabel") && chartObject(item);
      if ((isCallbackKey(key) && item != null) ||
          (formatter && item != null && (typeof item === "string" ? functionLiteral.test(item) : !timeTemplates))) {
        delete value[key];
        removed.push(where);
      } else visit(item,where);
    }
  }
  visit(source,"JSON");
  return removed.length ? {text:JSON.stringify(source), removed} : null;
}
