"use strict";

const byId = id => document.getElementById(id);
const report = byId("report");
const sourceInput = byId("source");
const layout = byId("layout");
const statusLine = byId("status");
const query = new URLSearchParams(location.search);
const mode = query.get("mode");
const embedded = query.has("embedded") && Boolean(window.ipc);
document.documentElement.toggleAttribute("data-embedded", embedded);
let presentation = mode === "edit" ? "split" : "view", summary = "", initializingScroll = true, readOnly = false;
const host = (kind, fields = {}) => {
  if (embedded) window.ipc.postMessage(JSON.stringify({kind, ...fields}));
};
const richNames = new Map([["echarts","차트"], ["mermaid","다이어그램"], ["calculator","계산기"], ["latex","수식"], ["math","수식"], ["svg","SVG 이미지"]]);
const md = window.markdownit({html: true, linkify: true}).use(window.markdownitFootnote);
function detailsMarkup(raw) {
  const allowed = /<details(?:\s+open(?:\s*=\s*["']?open["']?)?)?\s*>|<\/details\s*>|<\/?summary\s*>/gi;
  let safe = "", offset = 0;
  for (const match of raw.matchAll(allowed)) {
    safe += md.utils.escapeHtml(raw.slice(offset, match.index)) + match[0];
    offset = match.index + match[0].length;
  }
  return safe + md.utils.escapeHtml(raw.slice(offset));
}
md.renderer.rules.html_block = (tokens, index, _options, env) => {
  const content = tokens[index].content;
  // A chart written as an HTML page (a <div> and a <script> that draws into
  // it) shows the chart; the script itself is only read, never run.
  if (env?.blocks && /<script\b/i.test(content)) {
    const charts = htmlChartScripts(content).map(script => importedChart(script, "javascript", true)).filter(Boolean);
    if (charts.length) return charts.map(candidate => adaptedChart(env, tokens[index], candidate, undefined, true)).join("");
  }
  return detailsMarkup(content);
};
md.renderer.rules.html_inline = md.renderer.rules.html_block;
md.renderer.rules.list_item_open = (tokens, index, options, _env, renderer) => {
  const token = tokens[index];
  if (token.map) token.attrSet("data-task-line", String(token.map[0]));
  return renderer.renderToken(tokens, index, options);
};
let source = "", stored = "", revision = 0, dark = false, renderTimer, saveTimer, saveActive = false, initialized = false;
let chartSchema, calculatorSchema, visualPolicy, visualPreferences, renderTask = Promise.resolve(), composing = false;
let activeCharts = [], workingBlock = null, diagramNumber = 0;
let diagramTask = Promise.resolve();
const lazyBlocks = new Map();
const chartMounts = new Map();
const visualMounts = new Map();
const chartStates = new WeakMap();
const chartLayouts = new Map();
let chartViews = {};
let resizeFrame;
let expandedChart;
let chartSaveTask = Promise.resolve();

function placeChart(panel) {
  const {plan, key} = chartLayouts.get(panel);
  const view = chartViews[key];
  const section = panel.parentElement;
  section.classList.add("chart-frame");
  section.dataset.chartType = plan.type;
  section.toggleAttribute("data-column", Boolean(plan.column));
  if (plan.column) {
    const {scale, ratio, height, free} = AtlasVisualLayout.column(plan, visualPreferences, view);
    // The setting's own default leaves the width to the text.
    const cap = view?.fit || visualPreferences.chartMaximum === visualPolicy.maximum.chart
      ? visualPolicy.bounds.chartWidth[1] : visualPreferences.chartMaximum;
    section.toggleAttribute("data-free", free);
    section.toggleAttribute("data-rows", height !== undefined);
    section.style.setProperty("--visual-scale", scale);
    section.style.setProperty("--visual-cap", cap + "px");
    section.style.setProperty("--visual-ratio", ratio);
    section.style.setProperty("--visual-height", (height ?? 0) + "px");
    return;
  }
  const {width, ratio} = AtlasVisualLayout.size(visualPolicy, plan, visualPreferences, view);
  section.dataset.visualWidth = width;
  section.style.setProperty("--visual-width", width + "px");
  section.style.setProperty("--visual-ratio", ratio);
}

function chartKey(block, index) {
  const identity = block.id || String(index);
  const value = reportTitle + "\n" + identity + "\n" + block.content;
  let hash = 2166136261, salt = 5381;
  for (let i = 0; i < value.length; i++) {
    hash = Math.imul(hash ^ value.charCodeAt(i), 16777619);
    salt = Math.imul(salt, 33) ^ value.charCodeAt(i);
  }
  return (hash >>> 0).toString(16).padStart(8, "0") + (salt >>> 0).toString(16).padStart(8, "0");
}

function saveChartView(panel, view) {
  const {key} = chartLayouts.get(panel);
  if (view) chartViews[key] = view;
  else delete chartViews[key];
  placeChart(panel);
  resizeCharts();
  if (draftPreview === null) {
    chartSaveTask = chartSaveTask.catch(() => {}).then(() =>
      fetch("chart-view", {method:"POST", headers:{"Content-Type":"application/json"},
        body:JSON.stringify({key, view})})).then(response => {
        if (!response.ok) throw new Error("차트 크기를 저장하지 못했습니다.");
      }).catch(error => status(error.message, true));
  }
}

function chartSizeMenu(panel) {
  const {key} = chartLayouts.get(panel);
  const menu = element("details", undefined, "chart-size-menu");
  const controls = element("div", undefined, "chart-size-controls");
  const scale = element("select"), aspect = element("select");
  function choices(select, name, items) {
    select.setAttribute("aria-label", name);
    for (const [value, label] of items) {
      const option = element("option", label);
      option.value = value;
      select.append(option);
    }
  }
  choices(scale, "차트 배율", [["", "기본 크기"], ...[75,100,125,150].map(n => [n, n + "%"]), ["fit", "화면에 맞추기"]]);
  choices(aspect, "차트 종횡비", [["", "원본 비율"], ...["16:9","4:3","3:2","1:1"].map(r => [r,r])]);
  function refresh() {
    const view = chartViews[key];
    scale.value = view?.fit ? "fit" : String(view?.scale ?? "");
    aspect.value = view?.ratio ?? "";
  }
  function change() {
    const view = {fit: scale.value === "fit"};
    if (scale.value && !view.fit) view.scale = Number(scale.value);
    if (aspect.value) view.ratio = aspect.value;
    saveChartView(panel, view);
  }
  refresh();
  scale.addEventListener("change", change);
  aspect.addEventListener("change", change);
  controls.append(scale, aspect, button("크기 초기화", () => { saveChartView(panel, null); refresh(); }));
  menu.append(element("summary", "차트 크기"), controls);
  return menu;
}

// What a chart is drawn with: the post's text size, the app's colours and its
// typeface. Paper and saved pictures use a typeface every reader has.
const plainFace = '"Malgun Gothic", "Noto Sans CJK KR", sans-serif';
const paper = {surface: "#ffffff", subtle: "#f4f6fa", ink: "#151d29", muted: "#3e5064", border: "#d5dce7"};
let marketColors = {};
let chartStyle = "";
function chartLook(picture = false) {
  const printing = Boolean(printPreferences);
  const style = getComputedStyle(document.documentElement);
  const colors = printing ? paper : Object.fromEntries(Object.keys(paper).map(name =>
    [name, style.getPropertyValue("--" + name).trim() || paper[name]]));
  return {
    dark: dark && !printing, size: AtlasChartLook.labelSize(fontSize), colors,
    family: printing || picture ? plainFace : getComputedStyle(report).fontFamily,
    up: marketColors.up ?? "#e2555a", down: marketColors.down ?? "#3f7fd9",
  };
}
echarts.registerLocale("KO", AtlasChartLook.korean);
function newChart(target, look, options = {}) {
  return echarts.init(target, AtlasChartLook.theme(look), {renderer: "svg", locale: "KO", ...options});
}

/** Charts and diagrams are drawn again when what they are drawn with changes. */
function restyleCharts() {
  const style = JSON.stringify(chartLook());
  if (style === chartStyle || chartStyle === "") return;
  chartStyle = style;
  for (const chart of activeCharts.slice()) {
    const mount = visualMounts.get(chart.getDom());
    if (!mount) continue;
    putAway(chart);
    mount();
  }
  const colors = JSON.stringify(chartLook().colors);
  for (const [panel, mount] of visualMounts) {
    if (panel.dataset.drawnWith && panel.dataset.drawnWith !== colors) mount();
  }
}

/** Takes a chart off the page, keeping what was chosen in it. */
function putAway(chart) {
  const panel = chart.getDom();
  const configuration = chart.getOption();
  chartStates.set(panel, {
    selection: configuration.legend?.[0]?.selected,
    zoom: configuration.dataZoom?.map(({start, end}) => ({start, end})),
  });
  chart.dispose();
  activeCharts.splice(activeCharts.indexOf(chart), 1);
  panel.replaceChildren();
}

const lazyObserver = new IntersectionObserver(entries => {
  for (const entry of entries) if (entry.isIntersecting) activateBlock(entry.target);
}, {rootMargin:"650px 0px"});
function activateBlock(panel) {
  const task = lazyBlocks.get(panel);
  if (!task) return;
  lazyObserver.unobserve(panel);
  lazyBlocks.delete(panel);
  task();
  trimChartCache();
}

function trimChartCache() {
  if (activeCharts.length <= 24) return;
  const offscreen = activeCharts.filter(chart => {
    const panel = chart.getDom();
    const rect = panel.getBoundingClientRect();
    return chartMounts.has(panel) && (rect.bottom < -1300 || rect.top > innerHeight + 1300);
  });
  for (const chart of offscreen.slice(0, activeCharts.length - 24)) {
    const panel = chart.getDom();
    putAway(chart);
    panel.className = "pending pending-chart";
    lazyBlocks.set(panel, chartMounts.get(panel));
    lazyObserver.observe(panel);
  }
}
const calculatorValues = new Map();
const observer = new ResizeObserver(() => {
  if (!window.matchMedia("print").matches) resizeCharts();
});
observer.observe(report);

function resizeCharts() {
  if (resizeFrame !== undefined) return;
  resizeFrame = requestAnimationFrame(() => {
    resizeFrame = undefined;
    for (const chart of activeCharts) {
      const panel = chart.getDom();
      const width = panel.clientWidth;
      const height = panel.clientHeight;
      if (width && height && (width !== chart.getWidth() || height !== chart.getHeight())) {
        chart.resize({width, height, silent:true});
      }
    }
    expandedChart?.resize();
    fitTables();
  });
}

function prepareChartVectors() {
  for (const chart of activeCharts) {
    const panel = chart.getDom();
    const original = panel.querySelector("svg");
    if (!original) continue;
    const vector = original.cloneNode(true);
    vector.setAttribute("viewBox", "0 0 " + chart.getWidth() + " " + chart.getHeight());
    vector.removeAttribute("style");
    let image = panel.nextElementSibling;
    if (!image?.classList.contains("chart-print")) {
      image = element("img", undefined, "chart-print");
      image.alt = "차트";
      panel.after(image);
    }
    const xml = new XMLSerializer().serializeToString(vector);
    image.src = "data:image/svg+xml;base64," + bytesToBase64(new TextEncoder().encode(xml));
  }
}

function element(tag, text, className) {
  const result = document.createElement(tag);
  if (text !== undefined) result.textContent = text;
  if (className) result.className = className;
  return result;
}

function button(text, action) {
  const result = element("button", text);
  result.type = "button";
  result.addEventListener("click", action);
  return result;
}

function status(message, error = false) {
  statusLine.textContent = message;
  statusLine.toggleAttribute("data-error", error);
}

function showFailure(panel, error) {
  panel.className = "";
  panel.replaceChildren(element("div", error.message ?? String(error), "block-error"));
}

function mathPlaceholder(env, value, display) {
  const index = env.math.push({value, display}) - 1;
  const tag = display ? "div" : "span";
  return "<" + tag + ' data-tex="' + index + '"></' + tag + ">";
}

md.inline.ruler.before("escape", "atlas_math_inline", (state, silent) => {
  const start = state.pos;
  const escaped = state.src.startsWith("\\(", start);
  const opener = escaped ? "\\(" : "$";
  const close = escaped ? "\\)" : "$";
  if (!state.src.startsWith(opener, start)) return false;
  const bodyStart = start + opener.length;
  if (!escaped && (!state.src[bodyStart] || /[\s$]/.test(state.src[bodyStart]))) return false;
  let end = state.src.indexOf(close, bodyStart);
  while (!escaped && end >= 0 && state.src[end - 1] === "\\") end = state.src.indexOf(close, end + 1);
  if (end <= bodyStart || end >= state.posMax || end - bodyStart > 5000) return false;
  const content = state.src.slice(bodyStart, end);
  if (content.includes("\n") || (!escaped && (/\s$/.test(content) || /\d/.test(state.src[end + 1] ?? "")))) return false;
  if (!silent) state.push("atlas_math_inline", "", 0).content = content;
  state.pos = end + close.length;
  return true;
});
md.renderer.rules.atlas_math_inline = (tokens, index, _options, env) => mathPlaceholder(env, tokens[index].content, false);

md.block.ruler.before("fence", "atlas_math_block", (state, start, end, silent) => {
  if (state.sCount[start] - state.blkIndent >= 4) return false;
  const lineText = line => state.src.slice(state.bMarks[line] + state.tShift[line], state.eMarks[line]);
  const first = lineText(start);
  const environment = mathEnvironmentStart.exec(first);
  const open = first.startsWith("$$") ? "$$" : first.startsWith("\\[") ? "\\[" : environment ? "" : null;
  if (open === null) return false;
  const close = open === "$$" ? "$$" : open === "" ? "\\end{" + environment[1] + environment[2] + "}" : "\\]";
  if (open === "") {
    // \begin{equation} … \end{equation} as LaTeX writes it, without $$.
    let last = start;
    while (last < end && last - start <= 120 && !lineText(last).includes(close)) last++;
    if (last >= end || last - start > 120) return false;
    if (!silent) {
      const lines = [];
      for (let line = start; line <= last; line++) lines.push(lineText(line));
      const token = state.push("atlas_math_block", "", 0);
      token.content = lines.join("\n").trim().replace(/^\\begin\{equation\*?\}|\\end\{equation\*?\}$/g, "").trim();
      state.line = last + 1;
    }
    return true;
  }
  const firstBody = first.slice(open.length).trim();
  let last = start, body = firstBody;
  if (firstBody.endsWith(close)) {
    body = firstBody.slice(0, -close.length);
  } else {
    while (++last < end && last - start <= 80 && !lineText(last).trimEnd().endsWith(close)) {}
    if (last >= end || last - start > 80) return false;
    for (let line = start + 1; line <= last; line++) {
      const text = lineText(line).trimEnd();
      body += "\n" + (line === last ? text.slice(0, -close.length) : text);
    }
  }
  if (body.length > 10000) return false;
  if (!silent) {
    const token = state.push("atlas_math_block", "", 0);
    token.content = body.trim();
    state.line = last + 1;
  }
  return true;
}, {alt: ["paragraph", "blockquote", "list"]});
md.renderer.rules.atlas_math_block = (tokens, index, _options, env) => mathPlaceholder(env, tokens[index].content, true);

md.block.ruler.before("html_block", "atlas_svg", (state, start, end, silent) => {
  if (state.sCount[start] - state.blkIndent >= 4) return false;
  const lineText = line => state.src.slice(state.bMarks[line] + state.tShift[line], state.eMarks[line]);
  if (!/^<svg[\s>]/i.test(lineText(start))) return false;
  let last = start;
  while (last < end && last - start <= 2000 && !/<\/svg\s*>\s*$/i.test(lineText(last))) last++;
  if (last >= end) return false;
  if (!silent) {
    const lines = [];
    for (let line = start; line <= last; line++) lines.push(lineText(line));
    const token = state.push("atlas_svg", "", 0);
    token.content = lines.join("\n");
    token.map = [start, last + 1];
  }
  state.line = last + 1;
  return true;
}, {alt: ["paragraph"]});
md.renderer.rules.atlas_svg = (tokens, index, _options, env) => {
  const id = env.blocks.push({kind:"svg", content:tokens[index].content, map:tokens[index].map, adapted:true}) - 1;
  return '<section class="rich-block" data-rich="' + id + '"></section>';
};

const defaultFence = md.renderer.rules.fence;
function adaptedChart(env, token, candidate, id, adapted) {
  const index = env.blocks.push({kind:"echarts", id, content:JSON.stringify(candidate.option), original:token.content,
    removed:candidate.removed, adapted, map:token.map}) - 1;
  return '<section class="rich-block" data-rich="' + index + '"></section>';
}

md.block.ruler.before("fence", "atlas_inline_chart", (state, start, _end, silent) => {
  if (!readOnly || state.sCount[start] - state.blkIndent >= 4) return false;
  const lineText = line => state.src.slice(state.bMarks[line] + state.tShift[line], state.eMarks[line]);
  const match = /^(`+)[ \t]*(\{[^\r\n]*\})[ \t]*\1[ \t]*$/.exec(lineText(start));
  if (!match) return false;
  const candidate = importedChart(match[2], "json", false);
  if (!candidate) return false;
  if (!silent) {
    let title, unit;
    for (let line = start - 1; line >= Math.max(0, start - 6); line--) {
      const text = lineText(line).trim();
      if (!text || /^(?:차트 유형|Chart type)\s*:/i.test(text)) continue;
      const name = /^(?:제목|Title)\s*:\s*(.+)$/i.exec(text);
      const scale = /^(?:단위|Unit)\s*:\s*(.+)$/i.exec(text);
      if (!name && !scale) break;
      title ??= name?.[1];
      unit ??= scale?.[1];
    }
    const option = candidate.option;
    if (title && !option.title) option.title = {text:title};
    const axis = [option.yAxis, option.xAxis].find(axis => axis?.type === "value");
    if (unit && axis && !axis.name) axis.name = unit;
    const token = state.push("atlas_inline_chart", "", 0);
    token.content = match[2];
    token.meta = candidate;
    token.map = [start, start + 1];
  }
  state.line = start + 1;
  return true;
});
md.renderer.rules.atlas_inline_chart = (tokens, index, _options, env) =>
  adaptedChart(env, tokens[index], tokens[index].meta, undefined, true);

md.renderer.rules.fence = (tokens, index, options, env, self) => {
  const token = tokens[index];
  const kind = fenceKind(token.info);
  const words = fenceWords(token.info);
  const blockId = /(?:^|[\s{])(?:id\s*=\s*["']?|#)([\p{L}\p{N}_.:-]+)/u.exec(token.info)?.[1] ??
    /^\s*[\w.-]+:([\p{L}\p{N}_.-]+)/u.exec(token.info)?.[1];
  const plain = kind === "json" || kind === "json5" || kind === "jsonc" || !kind;
  const script = ["javascript","js","typescript","ts","jsx"].includes(kind) && chartCall.test(token.content);
  const charted = chartFenceNames.has(kind) || plain || script;
  // Only blocks named as charts or scripts are read as YAML, tables or code.
  const literal = chartFenceNames.has(kind) || script || kind === "yaml";
  const rich = (candidate, id = blockId) => adaptedChart(env, token, candidate, id, kind !== "echarts" || Boolean(candidate.split));

  // Several charts in one block: a JSON array of options, or one after another.
  if (charted || kind === "yaml") {
    const parts = splitChartObjects(token.content);
    const candidates = parts?.map(part => importedChart(part, kind, literal, words));
    if (candidates?.length && candidates.every(Boolean)) {
      return candidates.map((candidate, i) => rich({...candidate, split:true}, i ? undefined : blockId)).join("");
    }
  }
  const candidate = charted && (kind !== "echarts" || readOnly)
    ? importedChart(token.content, kind, literal, words) : null;
  if (candidate) return rich(candidate);
  if (kind === "html") {
    const svg = htmlSvg(token.content);
    if (svg) {
      const id = env.blocks.push({kind:"svg", id:blockId, content:svg, map:token.map, adapted:true}) - 1;
      return '<section class="rich-block" data-rich="' + id + '"></section>';
    }
    const charts = htmlChartScripts(token.content).map(text => importedChart(text, "javascript", true)).filter(Boolean);
    if (charts.length) return charts.map((item, i) => adaptedChart(env, token, item, i ? undefined : blockId, true)).join("");
  }
  if (kind === "dot") {
    const diagram = dotToMermaid(token.content);
    if (diagram) {
      const id = env.blocks.push({kind:"mermaid", id:blockId, content:diagram, original:token.content, map:token.map, adapted:true}) - 1;
      return '<section class="rich-block" data-rich="' + id + '"></section>';
    }
  }
  if (kind === "mermaid") {
    const option = xychartOption(mermaidSource(token.content));
    if (option) return rich({option, removed:[]});
  }
  if (chartFenceNames.has(kind) && kind !== "echarts") {
    return "<details class=chart-source><summary>차트 원본 보기</summary>" + defaultFence(tokens,index,options,env,self) + "</details>";
  }
  if (!richNames.has(kind)) return defaultFence(tokens, index, options, env, self);
  const id = env.blocks.push({kind, id:blockId, content: token.content, map: token.map,
    adapted: kind === "math" && !/^\s*(?:math|latex)\b/i.test(token.info)}) - 1;
  return '<section class="rich-block" data-rich="' + id + '"></section>';
};

const validateLink = md.validateLink;
md.validateLink = url => validateLink(url) || /^bytes:\/\/atlas-(?:report|attachment)-/.test(url) || /^data:image\/svg\+xml;base64,/i.test(url);
const defaultImage = md.renderer.rules.image;
md.renderer.rules.image = (tokens, index, options, env, self) => {
  const token = tokens[index];
  const location = token.attrGet("src") ?? "";
  if (/^bytes:\/\/atlas-(?:report-[a-f0-9]{64}\.(?:png|jpg)|attachment-[a-f0-9-]{36}\.(?:png|jpe?g|bmp))$/.test(location)) {
    token.attrSet("src", "image/" + location.slice(8));
  } else if (/^data:image\/(png|jpeg|gif|webp|svg\+xml);base64,[a-zA-Z0-9+/=]+$/i.test(location)) {
    if (location.startsWith("data:image/svg+xml;")) {
      try {
        const input = Uint8Array.from(atob(location.split(",")[1]), c => c.charCodeAt(0));
        const clean = cleanSvg(new TextDecoder().decode(input), false);
        token.attrSet("src", "data:image/svg+xml;base64," + bytesToBase64(new TextEncoder().encode(clean)));
      } catch (_) {
        return "<em>SVG 이미지를 읽을 수 없습니다.</em>";
      }
    }
  } else {
    return "<em>" + md.utils.escapeHtml(self.renderInlineAsText(token.children, options, env) || "이미지") + " · 파일에서 삽입</em>";
  }
  return defaultImage(tokens, index, options, env, self);
};

function cleanSvg(xml, diagram) {
  const cleaned = DOMPurify.sanitize(xml, {
    USE_PROFILES: {svg: true, svgFilters: true},
    FORBID_TAGS: ["a", "foreignObject", "image", "script", "animate", "animateMotion", "animateTransform", "set"],
    FORBID_ATTR: ["href", "xlink:href"],
    ...(diagram ? {} : {FORBID_TAGS: ["a", "foreignObject", "image", "script", "style", "use", "animate", "set"]}),
  });
  const parsed = new DOMParser().parseFromString(cleaned, "image/svg+xml");
  if (parsed.documentElement.localName !== "svg") throw new Error("SVG 형식을 확인하세요.");
  return cleaned;
}

function renderTex(panel, value, display) {
  if (display) panel.classList.add("math-display");
  try {
    katex.render(value, panel, {displayMode: display, trust: false, throwOnError: true, maxExpand: 200, maxSize: 12});
  } catch (error) {
    panel.textContent = "수식 오류 · " + error.message;
    panel.classList.add("block-error");
  }
}

const cartesianTypes = new Set(["line", "bar", "scatter", "effectScatter", "candlestick", "heatmap", "boxplot", "pictorialBar", "waterfall"]);
function chartOptions(raw) {
  const validated = validateChartOptions(raw, chartSchema);
  const root = validated.options.baseOption ?? validated.options;
  const initial = [root.series ?? validated.options.options?.[0]?.series ?? []].flat();
  if (initial.some(series => series.type === "waterfall")) {
    if (initial.length !== 1 || !root.series) throw new ChartOptionError("JSON.series", "워터폴 초기 계열은 한 개여야 합니다.", "단독 계열을 기본 옵션에 지정하세요.");
    root.series = initial;
    waterfall(root);
  }
  const axes = initial.some(series => series.coordinateSystem === "cartesian2d" ||
    (!series.coordinateSystem && cartesianTypes.has(series.type)));
  const heatmap = initial.find(series => series.type === "heatmap");
  const size = AtlasChartLook.labelSize(fontSize);
  AtlasChartLook.scaleText(validated.options, size);
  const title = AtlasChartLook.takeTitle(validated.options, root);
  const count = AtlasChartLook.points(root, initial);
  const {pies, beside} = AtlasChartLook.marks(root, initial, count);
  const named = pies ? [] : initial.filter(series => series.name);
  // One series is named by the title; a pie's slices are named beside them.
  const legend = root.legend === undefined
    ? !(pies && count <= 10) && !(initial.length === 1 && title) && (pies || named.length > 0)
    : root.legend !== false && [root.legend].flat().some(item => item?.show !== false);
  if (axes) {
    const hasYCategory = [root.yAxis].flat().some(axis => axis?.type === "category");
    const hasX = root.xAxis != null;
    root.xAxis ??= {type: hasYCategory || initial.some(series => ["scatter", "effectScatter"].includes(series.type)) ? "value" : "category"};
    root.yAxis ??= {type: "value"};
    const axis = [root.xAxis].flat()[0];
    if (axis?.type === "category" && axis.data == null && !root.dataset && !hasX && !heatmap) {
      axis.data = (initial[0].data ?? []).map((item, i) => item?.name ?? String(i + 1));
    }
    if (heatmap && !root.visualMap) {
      const values = (heatmap.data ?? []).map(item => (item?.value ?? item)?.[2]).filter(Number.isFinite);
      if (values.length) root.visualMap = {min: Math.min(...values), max: Math.max(...values), show: false};
    }
    if (root.dataZoom === undefined) {
      const zoomAxis = hasYCategory && !heatmap ? {yAxisIndex:0} : {xAxisIndex:0};
      root.dataZoom = [{type:"inside", ...zoomAxis, zoomOnMouseWheel:"ctrl", moveOnMouseWheel:false}];
      // The range bar comes with charts that have more than fits at a glance.
      if (count > (zoomAxis.yAxisIndex === 0 ? 45 : 30)) root.dataZoom.push(
        {type:"slider", ...zoomAxis, ...(zoomAxis.yAxisIndex === 0 ? {width:14,right:8} : {height:18,bottom:12})});
    }
    const slider = upright => [root.dataZoom].flat().some(zoom =>
      zoom?.type === "slider" && zoom.show !== false && (zoom.yAxisIndex != null) === upright);
    root.grid ??= AtlasChartLook.grid(root, {size, title: Boolean(root.title), legend, slider: slider(false), vertical: slider(true), beside});
  }
  if (!Array.isArray(root.legend)) {
    const top = root.title ? Math.round(size * 2.8) : 8;
    root.legend = root.legend === false || !legend && root.legend === undefined ? {show: false}
      : {type: "scroll", top, ...(root.legend?.left ?? root.legend?.right ?? root.legend?.x) === undefined ? {left: 14} : {}, ...root.legend};
    // Room the author left for a title that now stands above the chart.
    if (title && Number.isFinite(root.legend.top) && root.legend.top <= 60) root.legend.top = top;
  }
  if (!Array.isArray(root.tooltip)) {
    const tooltip = root.tooltip;
    root.tooltip = {trigger: axes && !heatmap && !initial.some(series => ["scatter","effectScatter"].includes(series.type)) ? "axis" : "item",
      ...tooltip, show: tooltip !== false && tooltip?.show !== false, renderMode: "richText", confine: true};
  }
  root.backgroundColor ??= "transparent";
  root.animation ??= false;
  return {...validated, root, initial, title};
}

const exportIcon = "path://M8 1v10M3 7l5 5 5-5M1 12v3h14v-3";
const dataIcon = "path://M1 2h14v12H1zM1 6h14M1 10h14M7 2v12";

function prepareChartRuntime(option, panel, block, title) {
  const stages = [option, option.baseOption, ...(option.options ?? []), ...(option.media ?? []).map(item => item.option)].filter(Boolean);
  for (const stage of stages) {
    for (const toolbox of [stage.toolbox].flat()) {
      if (!toolbox?.feature) continue;
      const {saveAsImage, dataView, ...features} = toolbox.feature;
      if (saveAsImage && saveAsImage.show !== false) {
        features.myAtlasSave = {show: true, title: saveAsImage.title ?? "차트 이미지 저장", icon: saveAsImage.icon ?? exportIcon,
          onclick: () => exportSvg(panel, saveAsImage.name || title, saveAsImage.type === "svg" ? "svg" : "png")};
      }
      if (dataView && dataView.show !== false) {
        features.myAtlasData = {show: true, title: dataView.title ?? "차트 데이터 보기", icon: dataView.icon ?? dataIcon,
          onclick: () => editBlock(block, true, dataView.readOnly !== false)};
      }
      toolbox.feature = features;
    }
    if (printPreferences) stage.animation = false;
  }
  function prepareTooltip(input) {
    if (!input || typeof input !== "object") return;
    for (const [key, value] of Object.entries(input)) {
      if (key === "source") continue;
      if (key === "tooltip") {
        for (const tooltip of [value].flat()) {
          if (typeof tooltip?.valueFormatter !== "string") continue;
          const template = tooltip.valueFormatter;
          tooltip.valueFormatter = number => template.replace(/\{(?:value|c)\}/g, () => String(number ?? ""));
        }
      }
      prepareTooltip(value);
    }
  }
  prepareTooltip(option);
}

function showChartWarnings(panel, warnings, count) {
  if (!count || panel.parentElement.querySelector(".chart-notices")) return;
  const details = element("details", undefined, "chart-notices");
  details.append(element("summary", "옵션 알림 " + count + "개"));
  const list = element("ul");
  for (const {path, reason} of warnings) {
    const row = element("li");
    row.append(element("code", path), document.createTextNode(" · " + reason));
    list.append(row);
  }
  if (count > warnings.length) list.append(element("li", "추가 알림 " + (count - warnings.length) + "개"));
  details.append(list);
  panel.after(details);
}

function waterfall(options) {
  const input = options.series[0];
  const data = input.data ?? [];
  const axis = Array.isArray(options.xAxis) ? options.xAxis[0] : options.xAxis;
  const labels = [];
  const columns = Array.from({length: 6}, () => []);
  let balance = 0;
  for (const [index, item] of data.entries()) {
    const value = Array.isArray(item) ? item[1] : item?.value ?? item;
    if (!Number.isFinite(value)) throw new Error("워터폴 값은 숫자여야 합니다.");
    const total = item?.total === true;
    const next = total ? value : balance + value;
    if (!Number.isFinite(next)) throw new Error("워터폴 누적값을 확인하세요.");
    const low = Math.min(total ? 0 : balance, next), high = Math.max(total ? 0 : balance, next);
    const increase = total || value >= 0;
    labels.push(item?.name ?? (Array.isArray(item) ? item[0] : axis?.data?.[index]) ?? String(index + 1));
    columns[0].push(Math.max(0, low));
    columns[1].push(Math.min(0, high));
    const pos = Math.max(0, high) - Math.max(0, low);
    const neg = Math.min(0, low) - Math.min(0, high);
    columns[2].push(increase ? pos : 0);
    columns[3].push(increase ? neg : 0);
    columns[4].push(increase ? 0 : pos);
    columns[5].push(increase ? 0 : neg);
    balance = next;
  }
  options.xAxis = {...axis, type: "category", data: labels};
  const names = ["기준선+", "기준선-", "증가", "증가", "감소", "감소"];
  options.series = columns.map((values, i) => ({
    type: "bar", name: names[i], stack: "waterfall", stackStrategy: "samesign",
    silent: i < 2, tooltip: {show: i >= 2}, itemStyle: {color: i < 2 ? "transparent" : i < 4 ? "#29978d" : "#cb596e"},
    data: values.map(value => value === 0 ? null : value),
  }));
  options.legend = {data: ["증가", "감소"], ...options.legend};
}

function bytesToBase64(bytes) {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 16384) binary += String.fromCharCode(...bytes.subarray(i, i + 16384));
  return btoa(binary);
}

function download(name, data, type) {
  const blob = data instanceof Blob ? data : new Blob([data], {type});
  if (embedded) {
    const end = name.lastIndexOf(".");
    blob.arrayBuffer().then(async bytes => {
      const response = await fetch("export", {
        method:"POST", headers:{"Content-Type":"application/json"},
        body: JSON.stringify({name:name.slice(0, end), format:name.slice(end + 1), content:bytesToBase64(new Uint8Array(bytes))}),
      });
      if (!response.ok) throw new Error(await response.text());
    }).catch(error => status("파일 저장 오류 · " + error.message, true));
    return;
  }
  const url = URL.createObjectURL(blob);
  const link = element("a");
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

function svgFileName(prefix, type) {
  return prefix.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_").slice(0, 90) + "." + type;
}

function exportSvg(target, title, type) {
  const serialized = chartPicture(target);
  if (!serialized) throw new Error("차트 렌더링이 끝난 후 내보내세요.");
  if (type === "svg") {
    download(svgFileName(title, type), serialized, "image/svg+xml");
    return;
  }
  const url = URL.createObjectURL(new Blob([serialized], {type: "image/svg+xml"}));
  const image = new Image();
  image.onload = () => {
    try {
      const canvas = element("canvas");
      canvas.width = Math.max(1, image.width * 2);
      canvas.height = Math.max(1, image.height * 2);
      canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
      canvas.toBlob(blob => {
        if (blob) download(svgFileName(title, "png"), blob);
        else status("PNG를 생성할 수 없습니다.", true);
      }, "image/png");
    } catch (error) {
      status("PNG 내보내기 실패 · " + error.message, true);
    } finally {
      URL.revokeObjectURL(url);
    }
  };
  image.onerror = () => {
    URL.revokeObjectURL(url);
    status("차트를 PNG로 변환할 수 없습니다.", true);
  };
  image.src = url;
}

/** The chart's title stands in the frame's head, where a chart without one
    says 차트. */
function setChartHeading(panel, heading) {
  const label = panel.parentElement.querySelector(".block-head strong");
  label.textContent = heading?.text || richNames.get("echarts");
  label.classList.toggle("block-title", Boolean(heading));
  panel.dataset.title = heading?.text ?? "";
  label.parentElement.querySelector(".block-subtitle")?.remove();
  if (heading?.subtext) label.after(element("span", heading.subtext, "block-subtitle"));
}

/** A chart as a picture of its own: its title, the surface behind it, and a
    typeface that is there wherever the file is opened. */
function chartPicture(panel) {
  const original = echarts.getInstanceByDom(panel);
  if (!original) return null;
  // The drawing sets a face's name in an attribute as it is, so a double
  // quote in it would break the file.
  const family = plainFace.replaceAll('"', "'");
  const look = {...chartLook(true), family}, width = original.getWidth(), height = original.getHeight();
  const chart = newChart(null, look, {ssr: true, width, height});
  let drawing;
  try {
    chart.setOption({...AtlasChartLook.setFace(original.getOption(), family), animation: false});
    drawing = chart.renderToSVGString();
  } finally { chart.dispose(); }
  const title = panel.dataset.title, top = title ? Math.round(look.size * 2.8) : 0;
  const escape = text => md.utils.escapeHtml(text);
  return `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${width}" height="${height + top}" viewBox="0 0 ${width} ${height + top}">`
    + `<rect width="100%" height="100%" fill="${escape(look.colors.surface)}"/>`
    + (title ? `<text x="14" y="${Math.round(look.size * 1.9)}" fill="${escape(look.colors.ink)}" font-family="${escape(family)}" font-size="${Math.round(look.size * 1.25)}" font-weight="600">${escape(title)}</text>` : "")
    + `<g transform="translate(0 ${top})">${drawing}</g></svg>`;
}

function renderChart(panel, actions, block) {
  panel.className = "chart";
  const {options, root, initial, dimensions, warnings, warningCount, title: heading} = chartOptions(block.content);
  const layout = chartLayouts.get(panel);
  layout.plan = AtlasVisualLayout.plan(visualPolicy, root, initial, dimensions);
  placeChart(panel);
  const state = chartStates.get(panel);
  const legend = [root.legend].flat()[0];
  if (state?.selection && legend) legend.selected = state.selection;
  if (state?.zoom) [root.dataZoom].flat().forEach((entry, index) => {
    if (entry && state.zoom[index]) Object.assign(entry, state.zoom[index]);
  });
  const title = heading?.text || [root.title].flat()[0]?.text || "atlas-chart";
  setChartHeading(panel, heading);
  prepareChartRuntime(options, panel, block, title);
  const chart = newChart(panel, chartLook());
  try {
    chart.setOption(options);
  } catch (error) {
    try { chart.dispose(); } catch { /* A partial render may have left an invalid view. */ }
    panel.className = "";
    throw new ChartOptionError("JSON", "ECharts가 차트를 구성하지 못했습니다.", error.message + " series, 축 인덱스와 데이터 형식을 확인하세요.");
  }
  activeCharts.push(chart);
  const removed = block.removed ?? [];
  showChartWarnings(panel,[...warnings,...removed.slice(0,50).map(path => ({
    path,reason:"실행 서식을 제외하고 차트 데이터를 표시했습니다.",
  }))],warningCount+removed.length);
  if (actions.dataset.chartControls) return;
  actions.dataset.chartControls = "true";
  actions.append(
    chartSizeMenu(panel),
    button("차트 확대", () => {
      activateBlock(panel);
      const original = echarts.getInstanceByDom(panel);
      if (!original) return;
      const content = element("div", undefined, "expanded-chart");
      content.style.setProperty("--expanded-ratio", original.getWidth() / original.getHeight());
      enlarge(title, content);
      expandedChart = newChart(content, chartLook());
      expandedChart.setOption(original.getOption());
    }),
    ...(!readOnly && draftPreview === null && !block.adapted ? [button("데이터 편집", () => editBlock(block, true))] : []),
    ...(embedded ? [button("데이터 복사", () => {
      const source = parseChartJson(block.content);
      const {series, dataset} = source.baseOption ?? source;
      copyText(JSON.stringify({series, ...(dataset ? {dataset} : {})}, null, 2), "차트 데이터를 복사했습니다.");
    })] : []),
    button("PNG", () => exportSvg(panel, title, "png")),
    button("SVG", () => exportSvg(panel, title, "svg")),
  );
}

/** Diagrams in the app's colours: its card for boxes, its ink for words. */
function diagramLook() {
  const {dark: night, colors: {surface, subtle, ink, muted, border}} = chartLook();
  const palette = AtlasChartLook.palettes[night ? "dark" : "light"];
  const mix = (color, part) => {
    const parts = value => [1, 3, 5].map(at => parseInt(value.slice(at, at + 2), 16));
    const [from, to] = [parts(surface), parts(color)];
    return "#" + from.map((value, i) => Math.round(value + (to[i] - value) * part).toString(16).padStart(2, "0")).join("");
  };
  const hex = /^#[0-9a-f]{6}$/i;
  if (![surface, subtle, ink, muted, border].every(value => hex.test(value))) return {theme: night ? "dark" : "neutral"};
  const series = Object.fromEntries(palette.flatMap((color, i) => [
    ["pie" + (i + 1), color], ["cScale" + i, mix(color, .4)], ["cScaleLabel" + i, ink], ["git" + i, mix(color, .55)], ["gitBranchLabel" + i, ink],
  ]));
  return {theme: "base", themeVariables: {
    darkMode: night, background: surface, fontFamily: plainFace, fontSize: "16px",
    primaryColor: subtle, primaryTextColor: ink, primaryBorderColor: mix(ink, .45), lineColor: muted, textColor: ink,
    secondaryColor: mix(palette[0], .22), secondaryTextColor: ink, secondaryBorderColor: border,
    tertiaryColor: mix(palette[2], .18), tertiaryTextColor: ink, tertiaryBorderColor: border,
    noteBkgColor: mix(palette[3], .2), noteTextColor: ink, noteBorderColor: border, edgeLabelBackground: surface,
    clusterBkg: mix(ink, .03), clusterBorder: border, titleColor: ink, pieTitleTextColor: ink, pieLegendTextColor: ink,
    pieSectionTextColor: "#ffffff", pieStrokeColor: surface, pieOuterStrokeColor: border, pieOpacity: "1",
    quadrant1Fill: mix(ink, .04), quadrant2Fill: mix(ink, .07), quadrant3Fill: mix(ink, .04), quadrant4Fill: mix(ink, .07),
    quadrantPointFill: palette[0], quadrantPointTextFill: ink, quadrantTitleFill: ink, quadrantXAxisTextFill: muted, quadrantYAxisTextFill: muted,
    gridColor: border, sectionBkgColor: mix(ink, .04), altSectionBkgColor: surface, sectionBkgColor2: mix(ink, .04),
    taskBkgColor: mix(palette[0], .45), taskBorderColor: palette[0], taskTextColor: ink, taskTextLightColor: ink, taskTextDarkColor: ink, taskTextOutsideColor: ink,
    activeTaskBkgColor: mix(palette[1], .45), activeTaskBorderColor: palette[1], doneTaskBkgColor: mix(ink, .15), doneTaskBorderColor: border,
    critBkgColor: mix(palette[7], .45), critBorderColor: palette[7], todayLineColor: palette[1],
    xyChart: {backgroundColor: surface, titleColor: ink, xAxisLabelColor: muted, xAxisTitleColor: muted, xAxisTickColor: border, xAxisLineColor: border,
      yAxisLabelColor: muted, yAxisTitleColor: muted, yAxisTickColor: border, yAxisLineColor: border, plotColorPalette: palette.join(",")},
    ...series,
  }, themeCSS: `.grid .tick line { stroke: ${border}; opacity: 1; } .grid .tick text { font-size: 12px; fill: ${muted}; } .section-root text { text-anchor: middle; }`};
}

const diagramOptions = () => ({
  startOnLoad: false, securityLevel: "strict", ...diagramLook(),
  htmlLabels: false, flowchart: {htmlLabels: false},
  gantt: {useWidth: 960, fontSize: 14, sectionFontSize: 14, barHeight: 28, barGap: 8, topPadding: 60, leftPadding: 110},
  maxTextSize: 28000, maxEdges: 500,
  secure: ["secure", "securityLevel", "startOnLoad", "maxTextSize", "maxEdges", "themeCSS"],
});

// One at a time: a plan's dates are a setting of the whole drawing library.
let diagramTurn = Promise.resolve();
function renderDiagram(panel, block) {
  const turn = diagramTurn.then(() => drawDiagram(panel, block));
  diagramTurn = turn.catch(() => {});
  return turn;
}

async function drawDiagram(panel, block) {
  if (block.content.length > 28000) throw new Error("Mermaid 블록이 너무 큽니다. 다이어그램을 나누세요.");
  // Settings lines are left out (the reader keeps its own safe settings).
  const content = mermaidSource(block.content);
  panel.className = "diagram";
  if (!panel.dataset.drawnWith) panel.textContent = "다이어그램을 그리는 중…";
  panel.dataset.drawnWith = JSON.stringify(chartLook().colors);
  // Dates in full run into each other: the year is left out of a plan within
  // about seven months, and the day out of a longer one.
  mermaid.initialize(diagramOptions());
  if (/^\s*gantt\b/m.test(content)) {
    const days = (content.match(/\d{4}-\d{2}-\d{2}/g) ?? []).map(Date.parse).filter(Number.isFinite);
    const span = days.length ? (Math.max(...days) - Math.min(...days)) / 864e5 : 0;
    mermaid.initialize({...diagramOptions(), gantt: {...diagramOptions().gantt, axisFormat: span > 210 ? "%Y-%m" : "%m/%d"}});
  }
  let svg;
  try {
    ({svg} = await mermaid.render("atlas-diagram-" + (++diagramNumber), content));
  } catch (error) {
    // Labels with brackets or colons are often left unquoted; try again with
    // them quoted before showing the error.
    const quoted = quoteMermaidLabels(content);
    if (quoted === content) throw error;
    document.getElementById("datlas-diagram-" + diagramNumber)?.remove();
    try { ({svg} = await mermaid.render("atlas-diagram-" + (++diagramNumber), quoted)); }
    catch { throw error; }
  }
  const text = cleanSvg(svg, true);
  const img = element("img");
  img.alt = "Mermaid 다이어그램";
  img.src = "data:image/svg+xml;base64," + bytesToBase64(new TextEncoder().encode(text));
  // Drawn at its own size (never wider than the column, never taller than
  // most of the window), so a small diagram is not blown up to the full width.
  const natural = Number(/max-width:\s*([\d.]+)px/.exec(text)?.[1] ??
    /viewBox="[\d.-]+\s+[\d.-]+\s+([\d.]+)/.exec(text)?.[1]);
  // Its words, drawn at 16, come out at the size of the post's text.
  if (natural > 0) {
    img.dataset.natural = natural;
    img.style.width = `calc(${natural}px * var(--diagram-scale, 1.15))`;
  }
  img.classList.add("diagram-image");
  panel.replaceChildren(img);
  enableImageZoom(img);
}

function renderCalculator(panel, block, index) {
  const cfg = calculatorConfig(block.content, calculatorSchema);
  panel.className = "calculator";
  if (cfg.title) panel.append(element("strong", cfg.title));
  const state = calculatorValues.get(index);
  const values = state?.source === block.content ? state.values : Object.create(null);
  calculatorValues.set(index, {source: block.content, values});
  const results = [];
  function update() {
    for (const [output, field] of results) {
      try {
        const value = field.calculate(values);
        output.textContent = new Intl.NumberFormat("ko-KR", {
          maximumFractionDigits: field.digits ?? 2,
          minimumFractionDigits: field.digits ?? 0,
        }).format(value) + (field.unit ? " " + field.unit : "");
        output.removeAttribute("title");
      } catch (error) {
        output.textContent = "계산 오류";
        output.title = error.message;
      }
    }
  }
  for (const [name, variable] of Object.entries(cfg.variables)) {
    values[name] ??= variable.value;
    const row = element("div", undefined, "variable");
    const label = (variable.label ?? name) + (variable.unit ? " (" + variable.unit + ")" : "");
    const number = element("input");
    const range = element("input");
    number.type = "number";
    range.type = "range";
    for (const input of [range, number]) {
      input.min = variable.min;
      input.max = variable.max;
      input.step = variable.step ?? 1;
      input.value = values[name];
    }
    range.setAttribute("aria-label", label + " 슬라이더");
    number.setAttribute("aria-label", label);
    range.addEventListener("input", () => {
      values[name] = Number(range.value);
      number.value = range.value;
      update();
    });
    number.addEventListener("input", () => {
      const value = number.valueAsNumber;
      if (!Number.isFinite(value) || value < variable.min || value > variable.max) return;
      values[name] = value;
      range.value = value;
      update();
    });
    number.addEventListener("change", () => { number.value = values[name]; });
    row.append(element("span", label), range, number);
    panel.append(row);
  }
  const group = element("div", undefined, "outputs");
  for (const field of cfg.outputs) {
    const result = element("div", undefined, "output");
    const value = element("output");
    result.append(element("span", field.label), value);
    group.append(result);
    results.push([value, field]);
  }
  panel.append(group);
  update();
}

function slug(value) {
  return value.trim().toLowerCase().replace(/[^\p{L}\p{N}_.:-]+/gu, "-").replace(/^-|-$/g, "") || "section";
}

function linkTarget(fragment) {
  let id;
  try { id = decodeURIComponent(fragment); } catch (_) { return null; }
  return document.getElementById(id) || document.getElementById(slug(id));
}

const wideReader = window.matchMedia("(min-width: 780px)");
let outlinePreference = null, outlineOpen = false, headings = [];
const foldedHeadings = new Set();
let tocFilter = "";
let reportTitle = "", reportByline = [];

function setOutline(open) {
  outlineOpen = open;
  const dock = open && wideReader.matches && presentation === "view";
  byId("toc-panel").hidden = !open;
  byId("toc-toggle").setAttribute("aria-expanded", String(open));
  document.documentElement.toggleAttribute("data-outline-open", dock);
  requestAnimationFrame(resizeCharts);
}

function restoreOutline() {
  const wanted = outlinePreference ?? (wideReader.matches && presentation === "view");
  setOutline(wanted && headings.length > 0 && presentation !== "edit");
}

wideReader.addEventListener("change", restoreOutline);

function jump(target) {
  if (target.hidden) target = report.querySelector(".article-identity") ?? report;
  for (let current = target.parentElement; current && current !== report; current = current.parentElement) {
    if (current.tagName === "DETAILS") current.open = true;
  }
  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  target.scrollIntoView({behavior: reducedMotion ? "auto" : "smooth", block:"start"});
  if (!wideReader.matches || presentation !== "view") setOutline(false);
}

function refreshOutline() {
  const panel = byId("toc-panel"), seen = new Set();
  const first = report.firstElementChild;
  const normalize = string => string.trim().toLowerCase().replace(/\s+/gu, " ");
  if (first?.tagName === "H1" && normalize(first.textContent) === normalize(reportTitle) && reportTitle.trim()) {
    first.hidden = true;
    first.dataset.duplicateTitle = "true";
  }
  function duplicateMetadata(line) {
    const field = /^([^:：]+)[:：]\s*(.+)$/u.exec(line.trim());
    if (!field) return false;
    const name = normalize(field[1]);
    const value = normalize(field[2]);
    const [date, author] = reportByline.map(normalize);
    return (date && value === date && ["분석 기준일","기준일","작성일","날짜","date"].includes(name))
      || (author && value === author && ["작성자","저자","author"].includes(name));
  }
  for (const part of Array.from(report.children).slice(0, 5)) {
    if (part.hidden) continue;
    if (part.matches("ul,ol")) {
      for (const item of part.children) {
        if (!duplicateMetadata(item.textContent)) break;
        item.hidden = true;
        item.dataset.duplicateMeta = "true";
      }
      if (!Array.from(part.children).every(item => item.hidden)) break;
    } else if (!part.matches("p") || !part.textContent.trim().split(/\r?\n/u).every(duplicateMetadata)) {
      break;
    }
    part.hidden = true;
    part.dataset.duplicateMeta = "true";
  }
  headings = [];
  const title = element("div", "목차", "toc-title");
  const progress = byId("reading-progress");
  title.append(progress);
  const search = element("input");
  search.type = "search";
  search.placeholder = "목차 검색";
  search.setAttribute("aria-label", "목차 검색");
  search.value = tocFilter;
  search.addEventListener("input", () => { tocFilter = search.value; filterOutline(); });
  title.append(search);
  panel.replaceChildren(title);
  const tree = element("div", undefined, "toc-tree");
  panel.append(tree);
  for (const heading of report.querySelectorAll("h1,h2,h3,h4")) {
    const name = heading.textContent;
    if (!name.trim()) continue;
    const base = slug(name);
    let id = base, suffix = 2;
    while (seen.has(id) || document.getElementById(id)) id = base + "-" + suffix++;
    seen.add(id);
    heading.id = id;
    if (heading.hidden) continue;
    const link = element("a", name);
    link.href = "#" + encodeURIComponent(id);
    link.addEventListener("click", event => {
      event.preventDefault();
      jump(heading);
    });
    const row = element("div", undefined, "toc-row toc-" + heading.tagName.toLowerCase());
    row.append(link);
    tree.append(row);
    headings.push({heading, link, row, id, level: Number(heading.tagName[1])});
  }
  for (const [i, item] of headings.entries()) {
    if (headings[i + 1]?.level <= item.level || !headings[i + 1]) continue;
    const fold = button("", () => {
      if (foldedHeadings.has(item.id)) foldedHeadings.delete(item.id);
      else foldedHeadings.add(item.id);
      filterOutline();
    });
    fold.className = "toc-fold";
    fold.setAttribute("aria-label", item.heading.textContent + " 하위 목차");
    item.fold = fold;
    item.row.prepend(fold);
  }
  filterOutline();
  if (reportTitle.trim()) {
    const identity = element("header", undefined, "article-identity");
    identity.append(element("h1", reportTitle));
    const byline = [...new Set(reportByline.map(value => value.trim()).filter(Boolean))].join("  ·  ");
    if (byline) identity.append(element("p", byline, "article-byline"));
    report.prepend(identity);
  }
  byId("toc-toggle").disabled = headings.length === 0;
  if (outlineOpen) setOutline(headings.length > 0);
  else restoreOutline();
  updateReadingPosition();
}

function filterOutline() {
  const needle = tocFilter.trim().toLocaleLowerCase("ko");
  let hiddenBelow = 0;
  for (const item of headings) {
    if (hiddenBelow && item.level <= hiddenBelow) hiddenBelow = 0;
    item.row.hidden = needle ? !item.link.textContent.toLocaleLowerCase("ko").includes(needle) : Boolean(hiddenBelow);
    const collapsed = !needle && foldedHeadings.has(item.id);
    if (!hiddenBelow && collapsed) hiddenBelow = item.level;
    if (item.fold) {
      item.fold.textContent = collapsed ? "▸" : "▾";
      item.fold.setAttribute("aria-expanded", String(!collapsed));
      item.fold.disabled = Boolean(needle);
    }
  }
}

let positionFrame = 0;
function updateReadingPosition() {
  positionFrame = 0;
  const maximum = document.documentElement.scrollHeight - window.innerHeight;
  byId("reading-progress").value = maximum > 0 ? Math.max(0, Math.min(1, window.scrollY / maximum)) : 1;
  if (!outlineOpen || !headings.length) return;
  const edge = document.querySelector(".appbar").getBoundingClientRect().bottom + 40;
  let current;
  for (const item of headings) {
    if (!item.heading.getClientRects().length) continue;
    if (item.heading.getBoundingClientRect().top > edge) {
      current ??= item.link;
      break;
    }
    current = item.link;
  }
  const before = byId("toc-panel").querySelector("[aria-current]");
  if (before === current) return;
  before?.removeAttribute("aria-current");
  if (current) {
    current.setAttribute("aria-current", "location");
    const tree = current.closest(".toc-tree");
    const linkBounds = current.getBoundingClientRect();
    const treeBounds = tree.getBoundingClientRect();
    if (linkBounds.height && (linkBounds.top < treeBounds.top || linkBounds.bottom > treeBounds.bottom)) {
      tree.scrollTop += linkBounds.top - treeBounds.top - tree.clientHeight * 0.35;
    }
  }
}

function enlarge(title, content) {
  byId("reader-enlargement-title").textContent = title;
  byId("reader-enlargement-body").replaceChildren(content);
  byId("reader-enlargement").showModal();
}
byId("reader-enlargement").addEventListener("close", () => {
  expandedChart?.dispose();
  expandedChart = undefined;
  byId("reader-enlargement-body").replaceChildren();
});
window.addEventListener("resize", resizeCharts);

function readerElements() {
  for (const table of report.querySelectorAll("table")) {
    const wrapper = element("div", undefined, "reader-table");
    const pane = element("div", undefined, "table-pane");
    pane.tabIndex = 0;
    pane.setAttribute("aria-label", "금융 데이터 표");
    const actions = element("div", undefined, "table-actions");
    const numericByColumn = [];
    for (const row of table.rows) {
      for (const cell of row.cells) {
        const value = cell.textContent.trim();
        if (cell.tagName !== "TD" || !value || /^[—–-]$/.test(value)) continue;
        const counts = numericByColumn[cell.cellIndex] ??= [0, 0];
        counts[0]++;
        if (value.split(/\s+/).some(word => word.length > 28)) cell.classList.add("long-word");
        else if (value.length > 22) cell.classList.add("prose-cell");
        else if (value.length > 9 && /\s/.test(value) && cell.tagName === "TD") cell.classList.add("phrase-cell");
        if (/^\(?[+−-]?(?:[$€₩]|KRW |USD )?[0-9][0-9,.]*(?:\s?(?:%|x|배|원|억|조|bps|p))?\)?$/iu.test(value)) {
          cell.classList.add("numeric");
          if (!cell.style.textAlign) cell.classList.add("numeric-right");
          counts[1]++;
        }
      }
    }
    for (const cell of table.tHead?.rows[0]?.cells ?? []) {
      const counts = numericByColumn[cell.cellIndex];
      if (counts?.[0] && counts[0] === counts[1] && !cell.style.textAlign) cell.classList.add("numeric-right");
      cell.scope = "col";
    }
    // A dash in a column of numbers stands where the numbers stand.
    for (const row of table.tBodies[0]?.rows ?? []) {
      for (const cell of row.cells) {
        const counts = numericByColumn[cell.cellIndex];
        if (counts?.[0] && counts[0] === counts[1] && !cell.style.textAlign) cell.classList.add("numeric-right");
      }
    }
    pane.classList.toggle("tall", table.rows.length > 30);
    function chooseRow(event) {
      const row = event.target.closest("tbody tr");
      if (row && !event.target.closest("a") && !window.getSelection()?.toString()) {
        row.classList.toggle("selected-row");
      }
    }
    table.addEventListener("click", chooseRow);
    actions.append(
      button("표 복사", () => copyText([...table.rows].map(row => [...row.cells].map(cell => cell.textContent.replace(/[\t\r\n]+/g, " ").trim()).join("\t")).join("\n"), "표를 복사했습니다.")),
      button("표 확대", () => {
        const expanded = table.cloneNode(true);
        expanded.querySelectorAll("[id]").forEach(node => node.removeAttribute("id"));
        expanded.addEventListener("click", chooseRow);
        const frame = element("div", undefined, "table-pane");
        frame.append(expanded);
        enlarge("금융 데이터 표", frame);
      }),
    );
    table.before(wrapper);
    pane.append(table);
    wrapper.append(pane, actions);
  }
  for (const code of report.querySelectorAll("pre")) {
    const wrapper = element("div", undefined, "reader-code");
    code.before(wrapper);
    wrapper.append(code, button("코드 복사", () => copyText(code.textContent, "코드를 복사했습니다.")));
  }
  for (const img of report.querySelectorAll("img")) enableImageZoom(img);
}

/** A table wider than the text is set closer when that brings it back to the
    text's edges, or when it would scroll otherwise; one that scrolls even then
    keeps its first column in view. Each step reads all tables at once. */
function fitTables() {
  if (window.matchMedia("print").matches) return;
  const panes = [...report.querySelectorAll(".reader-table > .table-pane")];
  if (!panes.length) return;
  const measure = list => list.map(pane => ({
    over: pane.scrollWidth > pane.clientWidth + 1,
    // Measured against a paragraph's own limit: the least width of the table.
    wide: pane.parentElement.offsetWidth > parseFloat(getComputedStyle(pane.parentElement).minInlineSize) + 1,
  }));
  panes.forEach(pane => pane.classList.remove("dense", "scrolls"));
  const normal = measure(panes);
  const tight = panes.filter((_, i) => normal[i].over || normal[i].wide);
  tight.forEach(pane => pane.classList.add("dense"));
  const dense = measure(tight);
  tight.forEach((pane, i) => {
    const before = normal[panes.indexOf(pane)];
    pane.classList.toggle("dense", before.over || !dense[i].wide);
    pane.classList.toggle("scrolls", dense[i].over);
  });
}

function enableImageZoom(img) {
    img.addEventListener("click", () => enlarge(img.alt || "이미지", img.cloneNode(false)));
    img.classList.add("zoomable-image");
    img.tabIndex = 0;
    img.setAttribute("role", "button");
    img.addEventListener("keydown", event => {
      if (event.key === "Enter" || event.key === " ") { event.preventDefault(); img.click(); }
    });
}

function renderSvg(panel, xml) {
  if (xml.length > 1024 * 1024) throw new Error("SVG 블록이 너무 큽니다.");
  const image = element("img");
  image.alt = "SVG 이미지";
  panel.className = "drawing";
  image.src = "data:image/svg+xml;base64," + bytesToBase64(new TextEncoder().encode(cleanSvg(xml, false)));
  panel.append(image);
  enableImageZoom(image);
}

async function renderReport(body, eager = !embedded) {
  report.dataset.rendered = "false";
  CSS.highlights?.delete("atlas-find");
  CSS.highlights?.delete("atlas-current");
  findMatches = [];
  chartStyle = JSON.stringify(chartLook());
  lazyObserver.disconnect();
  lazyBlocks.clear();
  chartMounts.clear();
  visualMounts.clear();
  chartLayouts.clear();
  if (byId("reader-enlargement").open) byId("reader-enlargement").close();
  activeCharts.forEach(chart => chart.dispose());
  activeCharts = [];
  const env = {blocks: [], math: []};
  const text = body || summary || "*Markdown 리포트를 붙여넣거나 가져오세요.*";
  // A whole report pasted inside one ```markdown fence is read as the report;
  // line numbers still point into the saved text.
  const inner = unwrapDocument(text);
  const tokens = md.parse(inner, env);
  if (inner !== text) {
    const offset = text.replace(/^\ufeff/, "").split(/\r?\n/).findIndex(line => line.trim()) + 1;
    for (const token of tokens) if (token.map) token.map = token.map.map(line => line + offset);
  }
  const html = md.renderer.render(tokens, md.options, env);
  report.innerHTML = DOMPurify.sanitize(html, {
    USE_PROFILES: {html: true},
    ALLOWED_URI_REGEXP: /^(?:https?:|mailto:|atlas:\/\/(?:record|stock|report|intelligence|telegram)\/|#|image\/)/i,
  });
  refreshOutline();
  readerElements();
  fitTables();
  report.querySelectorAll("a[href]").forEach(link => {
    link.rel = "noopener noreferrer";
    const href = link.getAttribute("href");
    if (href.startsWith("#")) {
      link.addEventListener("click", event => {
        event.preventDefault();
        const target = linkTarget(href.slice(1));
        if (target) jump(target);
      });
    } else if (embedded) {
      link.addEventListener("click", event => {
        event.preventDefault();
        if (/^(?:atlas:\/\/|https?:\/\/)/i.test(href)) host("follow", {url:href});
      });
    } else {
      link.target = "_blank";
    }
  });
  report.querySelectorAll("li").forEach(li => {
    const first = li.firstChild?.nodeName === "P" ? li.firstChild.firstChild : li.firstChild;
    if (first?.nodeType !== Node.TEXT_NODE || !/^\[[ xX]\] /.test(first.data)) return;
    const box = element("input");
    box.type = "checkbox";
    box.checked = first.data[1] !== " ";
    box.disabled = readOnly || draftPreview !== null || !embedded || !body || !li.dataset.taskLine;
    box.setAttribute("aria-label", first.data.slice(4).trim());
    box.addEventListener("change", () => {
      const lines = source.match(/[^\n]*\n|[^\n]+$/g) ?? [];
      const line = Number(li.dataset.taskLine);
      const checkmark = /^((?:[ \t]*> ?)*[ \t]*(?:[-+*]|\d{1,9}[.)])[ \t]+\[)[ xX](\])/;
      if (body !== source || !checkmark.test(lines[line] ?? "")) {
        box.checked = !box.checked;
        return;
      }
      lines[line] = lines[line].replace(checkmark, "$1" + (box.checked ? "x" : " ") + "$2");
      updateSource(lines.join(""));
    });
    first.data = first.data.slice(3);
    first.before(box);
  });
  for (const panel of report.querySelectorAll("[data-tex]")) {
    const item = env.math[Number(panel.dataset.tex)];
    if (item) renderTex(panel, item.value, item.display);
  }
  const jobs = [];
  for (const section of report.querySelectorAll("[data-rich]")) {
    const index = Number(section.dataset.rich);
    const block = env.blocks[index];
    if (!block) continue;
    if (block.id && !document.getElementById(block.id)) section.id = block.id;
    block.source = body;
    const head = element("div", undefined, "block-head");
    const actions = element("div", undefined, "block-actions");
    if (!readOnly && draftPreview === null && !block.adapted && (!embedded || body)) actions.append(button("코드 수정", () => editBlock(block, false)));
    head.append(element("strong", richNames.get(block.kind)), actions);
    const panel = element("div");
    section.append(head, panel);
    const n = block.kind;
    if (n === "echarts") {
      const key = chartKey(block, index);
      let plan;
      try {
        const raw = parseChartJson(block.content);
        const root = raw?.baseOption ?? raw;
        const series = [root?.series ?? raw?.options?.[0]?.series ?? []].flat().slice(0, 80);
        const dimensions = {};
        for (const [field, name, bounds] of [
          ["width", "width", visualPolicy.bounds.chartWidth],
          ["height", "height", visualPolicy.bounds.chartHeight],
          ["aspectRatio", "ratio", visualPolicy.bounds.ratio],
        ]) {
          const value = AtlasVisualLayout.ratio(root?.[field] ?? raw?.[field]);
          if (value >= bounds[0] && value <= bounds[1]) dimensions[name] = value;
        }
        plan = AtlasVisualLayout.plan(visualPolicy, root ?? {}, series, dimensions);
      } catch {
        plan = AtlasVisualLayout.plan(visualPolicy, {}, []);
      }
      chartLayouts.set(panel, {key, plan});
      placeChart(panel);
    }
    const mount = () => {
      if (!panel.isConnected) return;
      try {
        panel.className = "";
        if (n === "mermaid") {
          const task = diagramTask.catch(() => {}).then(async () => {
            if (!panel.isConnected) return;
            mermaid.initialize(diagramOptions());
            await renderDiagram(panel, block);
          }).catch(error => { if (panel.isConnected) showFailure(panel, error); });
          diagramTask = task;
          return task;
        }
        if (n === "echarts") {
          try { renderChart(panel, actions, block); }
          catch (error) {
            // Callbacks are left out and JavaScript-style options are read
            // as data, so the chart still shows; the saved text is unchanged.
            const converted = chartWithoutCallbacks(block.content);
            const literal = converted ? null : importedChart(block.content, "echarts", true);
            if (!converted && !literal) throw error;
            const content = converted ? converted.text : JSON.stringify(literal.option);
            const removed = converted ? converted.removed : literal.removed;
            renderChart(panel,actions,{...block,content,adapted:true,removed:[...(block.removed ?? []),...removed]});
          }
        }
        else if (n === "calculator") renderCalculator(panel, block, index);
        else if (n === "svg") renderSvg(panel, block.content);
        else renderTex(panel, block.content, true);
      } catch (error) {
        showFailure(panel, error);
        if (n === "echarts") {
          const details = element("details");
          details.append(element("summary","차트 원본 보기"),element("pre",block.original ?? block.content));
          panel.append(details);
        }
      }
    };
    if (n === "echarts" || n === "mermaid") visualMounts.set(panel, mount);
    if (!eager && (n === "echarts" || n === "mermaid" || n === "svg")) {
      panel.className = "pending " + (n === "echarts" ? "pending-chart" : "pending-diagram");
      lazyBlocks.set(panel, mount);
      if (n === "echarts") chartMounts.set(panel, mount);
      lazyObserver.observe(panel);
    } else {
      const task = mount();
      if (task) jobs.push(task);
    }
  }
  for (const key of calculatorValues.keys()) {
    if (env.blocks[key]?.kind !== "calculator") calculatorValues.delete(key);
  }
  await Promise.all(jobs);
  AtlasReaderNotes.paint();
  report.dataset.rendered = "true";
}

let draftPreview = null;

function queueRender(delay = 120) {
  clearTimeout(renderTimer);
  renderTimer = setTimeout(() => {
    renderTask = renderTask.catch(() => {}).then(() => renderReport(draftPreview ?? source)).catch(error => {
      status("리포트 표시 오류 · " + error.message, true);
    });
  }, delay);
}

function updateSource(next) {
  source = next;
  if (sourceInput.value !== next.replace(/\r\n?/g, "\n")) sourceInput.value = next;
  queueRender();
  host("dirty", {value:source !== stored || saveActive});
  if (source !== stored) status("저장 대기 중…");
  clearTimeout(saveTimer);
  saveTimer = setTimeout(save, 850);
}

async function save() {
  if (readOnly || saveActive || source === stored || composing) return;
  const text = source;
  saveActive = true;
  status("저장 중…");
  let saved = false;
  try {
    const response = await fetch("state", {
      method: "POST", headers: {"Content-Type": "application/json"},
      body: JSON.stringify({revision, text}),
    });
    if (!response.ok) throw new Error(await response.text());
    revision = await response.json();
    stored = text;
    if (window.crypto?.subtle) {
      const hash = new Uint8Array(await crypto.subtle.digest("SHA-256",new TextEncoder().encode(text)));
      AtlasReaderNotes.version(Array.from(hash,b=>b.toString(16).padStart(2,"0")).join(""));
      AtlasReaderNotes.paint();
    }
    saved = true;
    host("dirty", {value:source !== stored});
    status("자동 저장됨");
  } catch (error) {
    status("저장 실패 · " + error.message + " · Markdown 복사로 초안을 보관할 수 있습니다.", true);
  } finally {
    saveActive = false;
    if (saved && source !== stored) save();
  }
}

function setSplit(split) {
  configure(split ? "split" : "view", dark);
  byId("split").setAttribute("aria-pressed", String(split));
  byId("split").textContent = split ? "읽기 보기" : "분할 편집";
  requestAnimationFrame(resizeCharts);
}

const splitRatio = byId("split-ratio");
const splitSync = byId("split-sync");
let splitScrollTarget = null;
splitRatio.addEventListener("input", () => {
  const left = Number(splitRatio.value);
  layout.style.setProperty("--split-left", left / 50 + "fr");
  layout.style.setProperty("--split-right", (100 - left) / 50 + "fr");
  resizeCharts();
});
function synchronizeSplit(from, to) {
  if (presentation !== "split" || !splitSync.checked) return;
  if (splitScrollTarget === from) {
    splitScrollTarget = null;
    return;
  }
  const maximum = from.scrollHeight - from.clientHeight;
  if (maximum < 1) return;
  const top = (from.scrollTop / maximum) * (to.scrollHeight - to.clientHeight);
  if (Math.abs(top - to.scrollTop) < 1) return;
  splitScrollTarget = to;
  to.scrollTop = top;
}
sourceInput.addEventListener("scroll", () => synchronizeSplit(sourceInput, document.scrollingElement), {passive:true});
window.addEventListener("scroll", () => synchronizeSplit(document.scrollingElement, sourceInput), {passive:true});
splitSync.addEventListener("change", () => { splitScrollTarget = null; });

let reportFullscreen = false, fontSize = 20, hostPremium = false, readerTheme = "studio";
let readingSettings = false, readingActions = false;

function applyFontSize(value) {
  if (!Number.isFinite(value)) return;
  fontSize = Math.min(36, Math.max(14, value));
  document.documentElement.style.setProperty("--report-font-size", fontSize + "px");
  document.documentElement.style.setProperty("--diagram-scale", String(Math.max(.95, Math.min(1.6, fontSize / 16))));
}

function setVisualPreferences(preferences = {}) {
  const current = visualPreferences;
  const clamp = (value, min, max, fallback) => Number.isFinite(value) ? Math.max(min, Math.min(max, value)) : fallback;
  visualPreferences = {
    chartScale: [75,100,125,150].includes(preferences.chartScale) ? preferences.chartScale : 100,
    chartMaximum: clamp(preferences.chartMaximum, 560, 1920, visualPolicy.maximum.chart),
    tableMaximum: clamp(preferences.tableMaximum, 600, 1800, visualPolicy.maximum.table),
    tableSize: ["compact","normal","spacious"].includes(preferences.tableSize) ? preferences.tableSize : "normal",
  };
  if (current && Object.keys(current).every(key => current[key] === visualPreferences[key])) return;
  document.documentElement.style.setProperty("--table-limit", visualPreferences.tableMaximum + "px");
  document.documentElement.style.setProperty("--image-limit", visualPolicy.maximum.image + "px");
  document.documentElement.dataset.tableSize = visualPreferences.tableSize;
  for (const panel of chartLayouts.keys()) placeChart(panel);
}

function configure(next, nextDark, fullscreen = reportFullscreen, nextFont = fontSize, preferences) {
  const changedMeasure = nextFont !== fontSize || preferences &&
    (document.documentElement.dataset.readerWidth !== preferences.width ||
     document.documentElement.style.getPropertyValue("--outline-width") !== preferences.outlineWidth + "px");
  const active = changedMeasure && presentation === "view" && next === "view" && scrollY > 30
    ? headings.find(item => item.link.hasAttribute("aria-current"))?.heading : null;
  const before = active?.getBoundingClientRect().top;
  reportFullscreen = fullscreen;
  if (nextFont !== fontSize) applyFontSize(nextFont);
  if (readOnly) next = "view";
  const switched = next !== presentation;
  presentation = next;
  document.documentElement.toggleAttribute("data-focus", fullscreen);
  const root = document.documentElement;
  root.toggleAttribute("data-reading", next === "view");
  byId("reading-progress").hidden = next === "edit";
  if (preferences) {
    hostPremium = preferences.premium === true;
    readingSettings = preferences.readingSettings === true;
    readingActions = preferences.readingActions === true;
    setVisualPreferences(preferences.visuals);
    const changed = outlinePreference !== preferences.outline;
    outlinePreference = preferences.outline;
    root.dataset.readerWidth = ["focus", "wide", "maximum"].includes(preferences.width) ? preferences.width : "wide";
    readerTheme = ["dark", "light", "sepia"].includes(preferences.theme) ? preferences.theme : "studio";
    for (const [property, value, min, max, unit] of [
      ["--outline-width", preferences.outlineWidth, 180, 420, "px"],
      ["--reader-line", preferences.lineHeight, 1.25, 2, ""],
      ["--reader-gap", preferences.paragraphGap, 8, 24, "px"],
    ]) {
      if (Number.isFinite(value)) root.style.setProperty(property, Math.max(min, Math.min(max, value)) + unit);
    }
    if (changed) restoreOutline();
    applyAppLook(preferences);
  }
  if (readerTheme !== "studio") nextDark = readerTheme === "dark";
  root.toggleAttribute("data-sepia", readerTheme === "sepia");
  if (switched) restoreOutline();
  updateReadingPosition();
  layout.classList.toggle("split", next === "split");
  layout.classList.toggle("edit-only", next === "edit");
  if (nextDark !== dark) {
    applyTheme(nextDark);
    queueRender(0);
  }
  requestAnimationFrame(() => {
    if (active?.isConnected && Number.isFinite(before)) {
      window.scrollBy({top:active.getBoundingClientRect().top - before,behavior:"instant"});
    }
    restyleCharts();
    resizeCharts();
    updateReadingPosition();
  });
}

// The app's own post column and colours: 문서 너비 in the middle of the room,
// the card's colours while 읽기 테마 is 프로그램 테마, and the chosen body face.
const appColors = ["surface", "subtle", "ink", "muted", "border", "accent"];
function applyAppLook(preferences) {
  const root = document.documentElement;
  const measure = Number(preferences.measure);
  if (Number.isFinite(measure) && measure > 0) {
    root.style.setProperty("--app-measure", Math.max(600, Math.min(2000, measure)) + "px");
    root.dataset.appMeasure = "";
  } else {
    root.style.removeProperty("--app-measure");
    delete root.dataset.appMeasure;
  }
  const look = preferences.look || {};
  marketColors = {up: look.up, down: look.down};
  const color = value => typeof value === "string" && /^#[0-9a-f]{6}$/i.test(value) ? value : null;
  for (const name of appColors) {
    const value = readerTheme === "studio" ? color(look[name]) : null;
    if (value) root.style.setProperty("--" + name, value);
    else root.style.removeProperty("--" + name);
  }
  // The page around the text is the card it sits in, as on the native screens.
  const page = readerTheme === "studio" ? color(look.surface) : null;
  if (page) root.style.setProperty("--workspace", page);
  else root.style.removeProperty("--workspace");
  const rule = readerTheme === "studio" ? color(look.border) : null;
  if (rule) root.style.setProperty("--rule", rule);
  else root.style.removeProperty("--rule");
  const face = typeof look.font === "string" ? look.font.replace(/["\\<>;{}]/g, "").trim() : "";
  if (face) root.style.setProperty("--app-face", '"' + face + '", ');
  else root.style.removeProperty("--app-face");
}

function applyTheme(next) {
  dark = next;
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  byId("theme").textContent = dark ? "라이트 모드" : "다크 모드";
}

let printPreferences;
function printDone(result) {
  if (printPreferences) {
    const changed = printPreferences.mode !== presentation || printPreferences.dark !== dark;
    configure(printPreferences.mode, printPreferences.dark);
    printPreferences = undefined;
    if (embedded || changed) queueRender(0);
    else restyleCharts();
  }
  byId("print").disabled = false;
  if (result !== undefined) status(result ? "PDF를 저장했습니다." : "PDF를 저장할 수 없습니다.", !result);
}

async function printReport() {
  if (byId("print").disabled) return;
  byId("print").disabled = true;
  printPreferences = {mode:presentation, dark};
  try {
    clearTimeout(renderTimer);
    await renderTask;
    if (dark) applyTheme(false);
    if (presentation === "edit") configure("view", false);
    await renderReport(source, true);
    prepareChartVectors();
    await Promise.race([
      Promise.all([document.fonts.ready, ...Array.from(report.querySelectorAll("img"), img => img.decode().catch(() => {}))]),
      new Promise(resolve => setTimeout(resolve, 3500)),
    ]);
    if (embedded) host("print");
    else { window.print(); printDone(); }
  } catch (error) {
    printDone(false);
    status(error.message, true);
  }
}

window.addEventListener("beforeprint", prepareChartVectors);
window.addEventListener("afterprint", resizeCharts);

function replaceBlock(block, text) {
  if (source !== block.source) throw new Error("원문이 변경되었습니다. 블록을 다시 선택하세요.");
  const lines = source.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  const [start, end] = block.map;
  const opening = /^((?:[ \t]*> ?)*[ \t]*)(?:(?:[-+*]|\d{1,9}[.)])[ \t]+)?(`{3,}|~{3,})/.exec(lines[start]);
  if (!opening) throw new Error("이 위치의 블록은 Markdown 원문에서 편집하세요.");
  const [, container, fence] = opening;
  const prefix = container + " ".repeat(opening[0].length - container.length - fence.length);
  const eol = lines[start].endsWith("\r\n") ? "\r\n" : "\n";
  const closing = new RegExp("^" + (fence[0] === "~" ? "~" : "`") + "{" + fence.length + ",}[ \\t]*$");
  const fenced = end > start + 1 && closing.test(lines[end - 1].replace(/^(?:[ \t]*> ?)*[ \t]*/, "").trimEnd());
  text = text.replace(/\r\n?/g, "\n").replace(/\n$/, "");
  const body = text.split("\n");
  if (body.some(line => closing.test(line.trim()))) throw new Error("블록 안에 같은 닫기 구분자를 사용할 수 없습니다.");
  const content = body.map(line => prefix + line + eol).join("");
  const before = lines.slice(0, start + 1).join("");
  const newSource = before + (before.endsWith("\n") ? "" : eol) + content + lines.slice(fenced ? end - 1 : end).join("");
  updateSource(newSource);
}

function editBlock(block, dataOnly, dataReadOnly = false) {
  if (readOnly) return;
  const dialog = byId("block-dialog");
  const select = byId("series");
  workingBlock = {block, dataOnly, readOnly:dataReadOnly};
  byId("apply-block").hidden = dataReadOnly;
  byId("block-source").readOnly = dataReadOnly;
  byId("block-title").textContent = dataOnly ? (dataReadOnly ? "차트 데이터 보기" : "차트 데이터 편집") : richNames.get(block.kind) + " 코드 수정";
  byId("block-error").textContent = "";
  byId("series-label").hidden = !dataOnly;
  byId("data-grid").hidden = true;
  byId("block-source").hidden = false;
  byId("block-source").value = block.content;
  select.replaceChildren();
  if (dataOnly) {
    try {
      const cfg = parseChartJson(block.content);
      const base = cfg.baseOption ?? cfg;
      const datasets = [base.dataset ?? []].flat().filter(optionObject);
      const series = [base.series ?? cfg.options?.[0]?.series ?? []].flat().filter(item => optionObject(item) && (Object.hasOwn(item, "data") || !datasets.length));
      workingBlock.config = cfg;
      workingBlock.groups = [
        ...series.map((item, i) => ({item, property: "data", label: item.name || "계열 " + (i + 1)})),
        ...datasets.map((item, i) => ({item, property: "source", label: "데이터셋 " + (i + 1)})),
      ];
      if (!workingBlock.groups.length) throw new Error("계열 데이터는 코드 수정에서 확인하세요.");
      for (const group of workingBlock.groups) select.add(element("option", group.label));
      editDataGroup();
    } catch (error) {
      byId("block-error").textContent = error.message;
    }
  }
  dialog.showModal();
}

function gridValue(input) {
  const value = input.trim();
  if (value.length === 0) return null;
  try {
    return JSON.parse(value);
  } catch (error) {
    if (/^[{["]/.test(value)) throw error;
    return value;
  }
}

function recordDataGroup() {
  if (!workingBlock?.dataOnly || workingBlock.readOnly || workingBlock.groupIndex === undefined) return;
  const group = workingBlock.groups[workingBlock.groupIndex];
  if (workingBlock.grid) {
    group.item[group.property] = workingBlock.grid.map(input => gridValue(input.value));
  } else {
    const rows = JSON.parse(byId("block-source").value);
    if (!Array.isArray(rows) && !(group.property === "source" && optionObject(rows))) throw new Error("배열 또는 데이터셋 열 객체가 필요합니다.");
    group.item[group.property] = rows;
  }
}

function editDataGroup() {
  const grid = byId("data-grid");
  const area = byId("block-source");
  const index = byId("series").selectedIndex;
  const group = workingBlock.groups[index];
  const rows = group.item[group.property] ?? [];
  workingBlock.groupIndex = index;
  workingBlock.grid = null;
  grid.replaceChildren();
  grid.hidden = false;
  const useGrid = Array.isArray(rows) && rows.length > 0 && rows.length <= 250;
  area.hidden = useGrid;
  if (!useGrid) {
    grid.hidden = true;
    area.value = JSON.stringify(rows, null, 2);
    return;
  }
  const inputs = [];
  const table = element("table");
  const headings = element("tr");
  headings.append(element("th", "행"), element("th", "값 또는 JSON 데이터"));
  table.append(headings);
  function addRow(value) {
    const row = element("tr");
    const input = element("input");
    input.value = JSON.stringify(value);
    input.readOnly = workingBlock.readOnly;
    input.setAttribute("aria-label", "데이터 " + (inputs.length + 1));
    const cell = element("td"), remove = element("td");
    cell.append(input);
    if (!workingBlock.readOnly) {
      const removeRow = button("×", () => {
        inputs.splice(inputs.indexOf(input), 1);
        row.remove();
        table.querySelectorAll("tr td:first-child").forEach((cell, i) => { cell.textContent = i + 1; });
      });
      removeRow.title = "차트 데이터 행 삭제";
      removeRow.setAttribute("aria-label", removeRow.title);
      remove.append(removeRow);
    }
    row.append(element("td", String(inputs.length + 1)), cell, remove);
    table.append(row);
    inputs.push(input);
  }
  rows.forEach(addRow);
  workingBlock.grid = inputs;
  grid.append(table);
  if (!workingBlock.readOnly) grid.append(button("행 추가", () => addRow(null)));
}

byId("series").addEventListener("change", () => {
  try {
    recordDataGroup();
    editDataGroup();
    byId("block-error").textContent = "";
  } catch (error) {
    byId("series").selectedIndex = workingBlock.groupIndex;
    byId("block-error").textContent = error.message;
  }
});
byId("apply-block").addEventListener("click", () => {
  if (!workingBlock) return;
  try {
    let text = byId("block-source").value;
    if (workingBlock.dataOnly) {
      recordDataGroup();
      text = JSON.stringify(workingBlock.config, null, 2);
    }
    if (workingBlock.block.kind === "echarts") chartOptions(text);
    if (workingBlock.block.kind === "calculator") calculatorConfig(text, calculatorSchema);
    replaceBlock(workingBlock.block, text);
    byId("block-dialog").close();
  } catch (error) {
    byId("block-error").textContent = error.message;
  }
});

byId("split").addEventListener("click", () => setSplit(!layout.classList.contains("split")));
byId("theme").addEventListener("click", () => { applyTheme(!dark); queueRender(0); });
byId("print").addEventListener("click", () => printReport().catch(error => status(error.message, true)));
function acceptInput() {
  if (composing) return;
  const originalCRLF = source.includes("\r\n") && !/(^|[^\r])\n/.test(source);
  updateSource(originalCRLF ? sourceInput.value.replace(/\n/g, "\r\n") : sourceInput.value);
}
sourceInput.addEventListener("input", acceptInput);
sourceInput.addEventListener("compositionstart", () => {
  composing = true;
  clearTimeout(saveTimer);
});
sourceInput.addEventListener("compositionend", () => {
  composing = false;
  acceptInput();
});
sourceInput.addEventListener("keydown", event => {
  if (event.isComposing) return;
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
    event.preventDefault();
    clearTimeout(saveTimer);
    save();
  }
});
window.addEventListener("beforeunload", event => {
  if (initialized && source !== stored) {
    event.preventDefault();
    event.returnValue = "";
  }
});

async function copyText(text, message) {
  try {
    if (embedded) {
      const field = element("textarea");
      field.value = text;
      field.className = "clipboard-buffer";
      document.body.append(field);
      field.select();
      const copied = document.execCommand("copy");
      field.remove();
      if (!copied) throw new Error("클립보드를 사용할 수 없습니다.");
    } else {
      await navigator.clipboard.writeText(text);
    }
    status(message);
  } catch (error) {
    status("복사 실패 · " + error.message, true);
  }
}
for (const id of ["copy", "read-copy"]) byId(id).addEventListener("click", () => copyText(source, "Markdown을 복사했습니다."));
for (const id of ["download", "read-download"]) byId(id).addEventListener("click", () => {
  download(svgFileName(byId("report-title").textContent, "md"), source, "text/markdown;charset=utf-8");
});
byId("import").addEventListener("click", () => byId("markdown-file").click());
byId("markdown-file").addEventListener("change", async event => {
  const [file] = event.target.files;
  event.target.value = "";
  if (!file) return;
  if (file.size > 8 * 1024 * 1024) return status("Markdown 파일은 8 MiB 이하로 가져오세요.", true);
  const revisionBeforeRead = source;
  try {
    const text = new TextDecoder("utf-8", {fatal: true, ignoreBOM: true}).decode(await file.arrayBuffer());
    if (source !== revisionBeforeRead) return status("원문이 바뀌었습니다. 다시 가져오세요.", true);
    if (source.trim() && !confirm("현재 본문을 선택한 Markdown 파일로 바꾸시겠습니까?")) return;
    updateSource(text);
  } catch (error) {
    status("UTF-8 Markdown 파일을 읽을 수 없습니다. " + error.message, true);
  }
});
byId("image").addEventListener("click", () => byId("image-file").click());
byId("image-file").addEventListener("change", async event => {
  const [file] = event.target.files;
  event.target.value = "";
  if (!file) return;
  if (!/^image\/(png|jpeg|gif|webp|svg\+xml)$/.test(file.type) || file.size > 2 * 1024 * 1024) {
    return status("PNG, JPEG, GIF, WebP, SVG 중 2 MiB 이하의 파일을 선택하세요.", true);
  }
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (file.type === "image/svg+xml") cleanSvg(new TextDecoder().decode(bytes), false);
    const alt = file.name.replace(/[\[\]\\\r\n]/g, "");
    const line = "\n\n![" + alt + "](data:" + file.type + ";base64," + bytesToBase64(bytes) + ")\n";
    const start = sourceInput.selectionStart;
    const normalized = sourceInput.value;
    const replaced = normalized.slice(0, start) + line + normalized.slice(sourceInput.selectionEnd);
    updateSource(source.includes("\r\n") && !/(^|[^\r])\n/.test(source) ? replaced.replace(/\n/g, "\r\n") : replaced);
    sourceInput.setSelectionRange(start + line.length, start + line.length);
  } catch (error) {
    status("이미지를 삽입할 수 없습니다. " + error.message, true);
  }
});

function showFind() {
  byId("find-bar").hidden = false;
  byId("find-toggle").setAttribute("aria-expanded", "true");
  byId("find-query").focus();
  byId("find-query").select();
  findMatchesInArticle();
}
let findMatches = [], findIndex = -1;
function findMatchesInArticle() {
  findMatches = [];
  findIndex = -1;
  const needle = byId("find-query").value.trim().toLowerCase();
  if (needle) {
    const walker = document.createTreeWalker(report, NodeFilter.SHOW_TEXT, {
      acceptNode: node => node.parentElement.closest("[hidden],button,svg,.chart,.katex-mathml")
        ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
    });
    for (let node; (node = walker.nextNode()) && findMatches.length < 4000;) {
      const text = node.data.toLowerCase();
      if (text.length !== node.data.length) continue;
      for (let index = 0; (index = text.indexOf(needle, index)) >= 0 && findMatches.length < 4000; index += needle.length) {
        const range = new Range();
        range.setStart(node, index);
        range.setEnd(node, index + needle.length);
        findMatches.push(range);
      }
    }
  }
  if (window.Highlight && CSS.highlights) CSS.highlights.set("atlas-find", new Highlight(...findMatches));
  findNext();
}

function findNext(direction = 1) {
  const count = findMatches.length;
  const range = count ? findMatches[findIndex = (Math.max(findIndex, direction < 0 ? 0 : -1) + direction + count) % count] : null;
  byId("find-count").textContent = count ? (findIndex + 1) + " / " + count : (byId("find-query").value ? "일치 없음" : "");
  byId("find-next").disabled = byId("find-prev").disabled = !count;
  if (!range) {
    CSS.highlights?.delete("atlas-current");
    return;
  }
  let ancestor = range.startContainer.parentElement;
  for (let block = ancestor; block && block !== report; block = block.parentElement) {
    if (block.tagName === "DETAILS") block.open = true;
  }
  const rect = range.getBoundingClientRect();
  if (rect.top < innerHeight * 0.22 || rect.bottom > innerHeight * 0.82) {
    window.scrollBy({top: rect.top - innerHeight * 0.32, behavior:"instant"});
  }
  const scroll = ancestor.closest(".table-pane,pre");
  if (scroll && (rect.right > scroll.getBoundingClientRect().right || rect.left < scroll.getBoundingClientRect().left)) {
    scroll.scrollLeft += rect.left - scroll.getBoundingClientRect().left - 20;
  }
  if (window.Highlight && CSS.highlights) CSS.highlights.set("atlas-current", new Highlight(range));
  else {
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
  }
}

function closeFind() {
  byId("find-bar").hidden = true;
  byId("find-toggle").setAttribute("aria-expanded", "false");
  CSS.highlights?.delete("atlas-find");
  CSS.highlights?.delete("atlas-current");
  findMatches = [];
}
byId("toc-toggle").addEventListener("click", () => {
  const visible = byId("toc-panel").hidden;
  setOutline(visible);
  outlinePreference = visible;
  host("outline", {visible});
  updateReadingPosition();
});
byId("find-toggle").addEventListener("click", showFind);
byId("find-next").addEventListener("click", () => findNext());
byId("find-prev").addEventListener("click", () => findNext(-1));
byId("find-query").addEventListener("input", findMatchesInArticle);
byId("find-query").addEventListener("keydown", event => {
  if (event.key === "Enter") { event.preventDefault(); findNext(event.shiftKey ? -1 : 1); }
});
byId("find-close").addEventListener("click", closeFind);
window.addEventListener("keydown", event => {
  if (event.isComposing || event.defaultPrevented || document.querySelector("dialog[open]")) return;
  if (event.key === "Escape" && !byId("find-bar").hidden) {
    event.preventDefault();
    closeFind();
    return;
  }
  if (embedded && (readingActions || readingSettings || reportFullscreen || hostPremium) && event.key === "Escape" && event.isTrusted && !event.repeat) {
    event.preventDefault();
    host(readingActions ? "close_reader_actions" : readingSettings ? "close_reading_settings" : "exit_fullscreen");
    return;
  }
  if (!(event.ctrlKey || event.metaKey)) return;
  const key = event.key.toLowerCase();
  if (key === "f" && presentation !== "edit") { event.preventDefault(); showFind(); }
  if (presentation === "view" && !event.target.closest?.("input, textarea, [contenteditable]")) {
    if (key === "home" || key === "end") {
      event.preventDefault();
      goToEdge(key === "end");
    }
    if (["-", "=", "+"].includes(key)) {
      event.preventDefault();
      const step = key === "-" ? -2 : 2;
      if (hostPremium) host("zoom", {step});
      else if (!embedded) applyFontSize(fontSize + step);
    }
  }
  if (!embedded) return;
  if (readOnly && !hostPremium && event.isTrusted && !event.repeat && event.code === "KeyV" &&
      !event.altKey && !event.shiftKey && !event.target.closest?.("input, textarea, [contenteditable]")) {
    event.preventDefault();
    host("paste");
  }
  if (key === "k") { event.preventDefault(); host("search"); }
  if (key === "p") { event.preventDefault(); printReport(); }
});
function goToEdge(end) {
  window.scrollTo({top: end ? document.documentElement.scrollHeight : 0, behavior:"instant"});
}
let scrollTimer;
window.addEventListener("scroll", () => {
  if (!positionFrame) positionFrame = requestAnimationFrame(updateReadingPosition);
  if (!embedded || initializingScroll || presentation === "edit") return;
  clearTimeout(scrollTimer);
  scrollTimer = setTimeout(() => host("scroll", {y:Math.round(Math.max(0, window.scrollY))}), 240);
}, {passive:true});
window.atlasReport = {
  configure,
  previewDraft: text => {
    if (!embedded || typeof text !== "string") return;
    draftPreview = text;
    queueRender();
  },
  save,
  find: showFind,
  edge: goToEdge,
  preparePrint: printReport,
  printDone,
  printDialog: () => { window.print(); printDone(); },
};

(async function start() {
  sourceInput.disabled = true;
  const load = async path => {
    const response = await fetch(path);
    if (!response.ok) throw new Error("앱에서 리포트를 다시 여세요.");
    return response.json();
  };
  const [state, chart, calculator, policy] = await Promise.all([
    load("state"), load("chart.schema.json"), load("calculator.schema.json"), load("visual-policy.json"),
  ]);
  await AtlasReaderNotes.init(state);
  visualPolicy = policy;
  chartViews = state.chartViews ?? {};
  setVisualPreferences({
    chartScale: Number(query.get("chartScale")),
    chartMaximum: query.has("chartMaximum") ? Number(query.get("chartMaximum")) : undefined,
    tableMaximum: query.has("tableMaximum") ? Number(query.get("tableMaximum")) : undefined,
    tableSize: query.get("tableSize"),
  });
  chartSchema = chart;
  calculatorSchema = calculator;
  readOnly = state.readOnly === true;
  document.documentElement.toggleAttribute("data-reader", readOnly);
  {
    const toolbar = document.querySelector(".appbar");
    const measureToolbar = () => {
      document.documentElement.style.setProperty("--reader-toolbar", toolbar.getBoundingClientRect().height + "px");
    };
    new ResizeObserver(measureToolbar).observe(toolbar);
    measureToolbar();
  }
  source = stored = state.text;
  revision = state.revision;
  summary = state.summary ?? "";
  reportTitle = state.title;
  reportByline = state.byline ?? [];
  byId("report-title").textContent = reportTitle;
  byId("report-byline").textContent = reportByline.filter(Boolean).join("  ·  ");
  byId("report-byline").hidden = !byId("report-byline").textContent;
  document.title = state.title + " · Investment Atlas";
  sourceInput.value = source;
  sourceInput.disabled = false;
  // Chart labels are measured as they are drawn, so their face comes first.
  await Promise.race([document.fonts.load('16px "Atlas Pretendard"', "가A1"), new Promise(done => setTimeout(done, 1200))]).catch(() => {});
  applyTheme(state.dark);
  applyFontSize(query.has("font") ? Number(query.get("font")) : 20);
  setSplit(mode === "edit");
  initialized = true;
  renderTask = renderReport(source);
  await renderTask;
  host("ready");
  requestAnimationFrame(() => {
    window.scrollTo(0, state.scroll ?? 0);
    requestAnimationFrame(() => { initializingScroll = false; });
  });
  if (mode === "print") await printReport();
})().catch(error => {
  status("리포트를 열 수 없습니다. " + error.message, true);
  host("error", {message:error.message});
});
