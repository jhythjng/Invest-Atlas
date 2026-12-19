"use strict";

// The option catalog is an offline snapshot of the Apache ECharts documentation.
// It determines compatibility. The rules below determine which JSON can reach the renderer.
class ChartOptionError extends Error {
  constructor(path, problem, alternative) {
    super(path + " · " + problem + " " + alternative);
    this.path = path;
  }
}

const optionCatalogs = new WeakMap();
const optionObject = value => value !== null && typeof value === "object" && !Array.isArray(value);
const optionPath = (path, key) => /^[A-Za-z_$][\w$]*$/.test(key) ? path + "." + key : path + "[" + JSON.stringify(key) + "]";
const forbiddenKeys = new Set(["__proto__", "prototype", "constructor"]);
const callbackKeys = new Set(["renderItem", "optionToContent", "contentToOption", "onclick", "ondblclick",
  "ondrag", "ondragstart", "ondragend", "onmouseover", "onmouseout", "onmousemove", "onmousedown", "onmouseup",
  "onwheel", "onmousewheel", "oncontextmenu", "onmouseenter", "onmouseleave", "onglobalout",
  "onload", "onerror", "during", "done", "aborted"]);
const isCallbackKey = name => callbackKeys.has(name) || callbackKeys.has(name.toLowerCase());
const urlOptions = new Set(["link", "sublink", "href", "appendTo", "appendToBody", "extraCssText", "className"]);
const objectComponents = new Set(["title", "legend", "grid", "xAxis", "yAxis", "polar", "radiusAxis", "angleAxis",
  "tooltip", "radar", "axisPointer", "toolbox", "graphic", "dataset", "dataZoom", "visualMap", "brush", "geo",
  "parallel", "parallelAxis", "singleAxis", "timeline", "calendar", "matrix", "thumbnail", "aria", "textStyle", "stateAnimation"]);
const componentBooleans = new Set(["legend", "tooltip", "aria"]);
const nestedObjects = new Set(["label", "labelLine", "axisLabel", "axisLine", "axisTick", "axisPointer", "itemStyle",
  "lineStyle", "areaStyle", "textStyle", "subtextStyle", "markLine", "markPoint", "markArea", "emphasis", "blur", "select",
  "encode", "rich", "feature", "selected", "shape", "style"]);
const allowedToolbox = new Set(["dataZoom", "restore", "magicType", "brush", "dataView", "saveAsImage"]);
const functionLiteral = /^\s*(?:(?:async\s+)?function\s*\*?\s*(?:[\w$]+\s*)?\(|(?:async\s+)?(?:\([^)]*\)|[\w$]+)\s*=>|(?:new\s+)?Function\s*\(|eval\s*\()/i;
const rasterImage = /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/]+={0,2}$/i;

const lenientJson = raw => {
  const reader = typeof parseLenient === "function" ? parseLenient
    : typeof require === "function" ? require("./md-normalize.js").parseLenient : null;
  return reader ? reader(raw) : undefined;
};

function parseChartJson(raw) {
  if (raw.length > 1024 * 1024) {
    throw new ChartOptionError("JSON", "블록이 1 MiB를 초과합니다.", "데이터를 분리하거나 표본 수를 줄이세요.");
  }
  let source;
  try {
    source = JSON.parse(raw);
  } catch (error) {
    // Comments, trailing commas, bare keys, single or typographic quotes and
    // NaN are read as the JSON they stand for; the saved text is unchanged.
    source = lenientJson(raw);
  }
  if (source === undefined) {
    let error;
    try { JSON.parse(raw); } catch (failure) { error = failure; }
    const offset = /position (\d+)/i.exec(error.message);
    const location = offset ? raw.slice(0, Number(offset[1])).split("\n") : null;
    const detail = location ? " · " + location.length + "행 " + (location.at(-1).length + 1) + "열" : "";
    throw new ChartOptionError("JSON" + detail, "올바른 JSON 문법이 아닙니다.",
      "키와 문자열에 큰따옴표를 쓰고 마지막 쉼표, 주석, JavaScript 함수를 제거하세요.");
  }
  if (!optionObject(source)) throw new ChartOptionError("JSON", "최상위 옵션은 객체여야 합니다.", '예시 {"series":[{"type":"line","data":[1,2]}]}');
  let count = 0;
  function inspect(value, path, depth) {
    if (++count > 150000 || depth > 32) throw new ChartOptionError(path, "데이터의 크기 또는 깊이 한도를 초과했습니다.", "일부 데이터를 별도 블록으로 분리하세요.");
    if (Array.isArray(value)) {
      value.forEach((item, index) => inspect(item, path + "[" + index + "]", depth + 1));
    } else if (optionObject(value)) {
      for (const [key, item] of Object.entries(value)) {
        const child = optionPath(path, key);
        if (forbiddenKeys.has(key)) throw new ChartOptionError(child, "예약된 키는 허용되지 않습니다.", "데이터 열 또는 옵션 이름을 바꾸세요.");
        inspect(item, child, depth + 1);
      }
    } else if (typeof value === "number" && !Number.isFinite(value)) {
      throw new ChartOptionError(path, "숫자가 유한하지 않습니다.", "유한한 숫자 또는 null을 쓰세요.");
    }
  }
  inspect(source, "JSON", 0);
  return source;
}

function catalogTrees(schema) {
  if (optionCatalogs.has(schema)) return optionCatalogs.get(schema);
  const trees = new Map();
  for (const [part, paths] of Object.entries(schema["x-atlas-paths"])) {
    const tree = new Map();
    for (const path of paths) {
      let branch = tree;
      for (const part of path.split(".")) {
        if (!branch.has(part)) branch.set(part, new Map());
        branch = branch.get(part);
      }
    }
    trees.set(part, tree);
  }
  const catalog = {trees, root: new Set(schema["x-atlas-root"]), series: new Set(schema["x-atlas-series"])};
  optionCatalogs.set(schema, catalog);
  return catalog;
}

function cleanFormatter(value) {
  const entities = {"&lt;":"<", "&gt;":">", "&amp;":"&", "&quot;":"\"", "&#39;":"'", "&nbsp;":" "};
  return value
    .replace(/<\s*br\s*\/?>|<\s*\/\s*(?:p|div|li)\s*>/gi, "\n")
    .replace(/<\s*\/?\s*[A-Za-z][^<>]*>/g, "")
    .replace(/&(?:lt|gt|amp|quot|nbsp);|&#39;/g, entity => entities[entity]);
}

function validateChartOptions(raw, schema) {
  const source = parseChartJson(raw);
  const {trees, root, series} = catalogTrees(schema);
  const warnings = [];
  let warningCount = 0;
  function warn(path, reason) {
    warningCount++;
    if (warnings.length < 50) warnings.push({path, reason});
  }
  function rejectCode(path) {
    throw new ChartOptionError(path, "실행 가능한 코드나 콜백은 허용되지 않습니다.", '문자열 템플릿 "{b}: {c}", "{value}%" 또는 고정 JSON 값을 쓰세요.');
  }

  function formatter(value, path) {
    if (typeof value !== "string" || functionLiteral.test(value)) rejectCode(path);
    if (value.length > 4096) throw new ChartOptionError(path, "문자열 템플릿이 너무 깁니다.", "4096자 이내로 줄이세요.");
    const text = cleanFormatter(value);
    if (text !== value) warn(path, "HTML 서식을 일반 텍스트와 줄바꿈으로 변환했습니다. 색상은 rich 스타일을 사용할 수 있습니다.");
    return text;
  }

  function clean(value, tree, path, key, component = "") {
    if (value === null) return null;
    if (key === "source" && component === "dataset") return value;
    if (key === "formatter" && /\.axisLabel\.formatter$/.test(path) && optionObject(value)) {
      const time = {};
      for (const [name, template] of Object.entries(value)) {
        const where = optionPath(path, name);
        if (name === "inherit" && typeof template === "boolean") {
          time[name] = template;
        } else if (/^(?:year|month|day|hour|minute|second|millisecond|none)$/.test(name)) {
          time[name] = Array.isArray(template) ? template.map((item, index) => formatter(item, where + "[" + index + "]")) : formatter(template, where);
        } else {
          warn(where, "시간 축 템플릿에는 year, month, day 등의 시간 단위를 사용하세요.");
        }
      }
      return time;
    }
    if (key === "formatter" || key === "valueFormatter") return formatter(value, path);
    if (typeof value === "string") {
      if (["animationDelay", "animationDuration", "animationDelayUpdate", "animationDurationUpdate", "min", "max",
        "symbolSize", "position", "labelLayout"].includes(key) && functionLiteral.test(value)) rejectCode(path);
      if ((/^image:\/\//i.test(value) && !rasterImage.test(value.slice(8))) ||
          (key === "image" && !rasterImage.test(value)) || (["backgroundColor", "color", "fill", "stroke", "filter"].includes(key) && /url\s*\(/i.test(value))) {
        warn(path, "외부 이미지 또는 URL을 사용하는 스타일은 건너뛰었습니다. 내장 PNG·JPEG·GIF·WebP 데이터로 바꾸세요.");
        return undefined;
      }
      return value;
    }
    if (Array.isArray(value)) {
      return value.map((item, index) => clean(item, tree, path + "[" + index + "]", key, component) ?? null);
    }
    if (!optionObject(value)) return value;
    const copy = {};
    for (const [name, item] of Object.entries(value)) {
      const child = optionPath(path, name);
      if (isCallbackKey(name)) {
        if (item != null) rejectCode(child);
        continue;
      }
      const axisLink = name === "link" && (component === "axisPointer" || key === "axisPointer") && Array.isArray(item);
      if (urlOptions.has(name) && !axisLink) {
        if (item != null && item !== false) warn(child, "이 옵션은 차트에서 외부 이동을 열거나 HTML 스타일을 추가합니다. 제목·스타일은 JSON 옵션으로 지정하세요.");
        continue;
      }
      if (name === "reg" && component === "dataset" && path.includes(".transform")) {
        throw new ChartOptionError(child, "사용자 정규식은 데이터 변환에서 사용할 수 없습니다.", "filter의 =, !=, >, < 조건을 사용하세요.");
      }
      if (key === "feature" && component === "toolbox" && !allowedToolbox.has(name)) {
        warn(child, "이 도구 모음 항목은 제공되지 않습니다. dataZoom, restore 또는 saveAsImage 등을 사용하세요.");
        continue;
      }
      const next = tree?.get(name) ?? tree?.get("*");
      const dynamic = ["encode", "rich", "selected", "source", "shape", "style", "textStyle", "stateAnimation"].includes(key);
      const markerPosition = /\.mark(?:Line|Point|Area)\.data\b/.test(path) &&
        /^(?:type|name|value|valueDim|valueIndex|coord|xAxis|yAxis|x|y)$/.test(name);
      if (tree?.size && next === undefined && !dynamic && !markerPosition && name !== "valueFormatter" && !(name === "total" && component === "series")) {
        warn(child, "현재 렌더러에 등록되지 않은 옵션입니다. 이 항목을 제외한 설정으로 표시했습니다.");
        continue;
      }
      if (nestedObjects.has(name) && item !== null && !optionObject(item)) {
        warn(child, "객체 설정이 필요합니다. 예시 {}. 잘못된 설정을 건너뛰었습니다.");
        continue;
      }
      const cleanItem = clean(item, name === "children" && component === "graphic" ? trees.get("graphic")?.get("elements") : next, child, name, component);
      if (cleanItem !== undefined) copy[name] = cleanItem;
    }
    if (key === "tooltip") {
      if (copy.renderMode === "html") warn(path + ".renderMode", "툴팁을 SVG 리치 텍스트로 표시했습니다.");
      copy.renderMode = "richText";
    }
    if (key === "transform" && component === "dataset" && copy.type !== "sort" && copy.type !== "filter") {
      throw new ChartOptionError(path + ".type", "이 데이터 변환은 내장되어 있지 않습니다.", "sort 또는 filter를 쓰거나 변환한 행을 dataset.source에 넣으세요.");
    }
    return copy;
  }

  function cleanOption(option, path, patch = false) {
    if (!optionObject(option)) throw new ChartOptionError(path, "옵션 객체를 기대했습니다.", "중괄호로 설정을 묶으세요.");
    const output = {};
    for (const [key, value] of Object.entries(option)) {
      const where = optionPath(path, key);
      if (isCallbackKey(key) && value != null) rejectCode(where);
      if (!root.has(key)) {
        warn(where, "현재 렌더러에 등록되지 않은 옵션입니다. 이 항목을 제외한 설정으로 표시했습니다.");
        continue;
      }
      if (key === "baseOption") {
        output[key] = cleanOption(value, where, true);
      } else if (key === "media" || key === "options") {
        if (!Array.isArray(value)) {
          warn(where, "배열이 필요합니다. 잘못된 옵션을 건너뛰었습니다.");
          continue;
        }
        output[key] = value.map((item, index) => {
          const entry = where + "[" + index + "]";
          if (key === "options") return cleanOption(item, entry, true);
          if (!optionObject(item)) throw new ChartOptionError(entry, "반응형 설정 객체가 필요합니다.", "query와 option을 지정하세요.");
          const result = {option: cleanOption(item.option, entry + ".option", true)};
          if (item.query != null) {
            if (!optionObject(item.query)) throw new ChartOptionError(entry + ".query", "크기 조건은 객체여야 합니다.", '예시 {"maxWidth": 560}');
            result.query = {};
            for (const [name, number] of Object.entries(item.query)) {
              if (/^(?:(?:min|max)(?:Width|Height|AspectRatio)|width|height|aspectRatio)$/.test(name) && Number.isFinite(number) && number >= 0) {
                result.query[name] = number;
              } else {
                warn(optionPath(entry + ".query", name), "너비·높이·화면 비율에는 0 이상의 숫자를 쓰세요.");
              }
            }
            if (!Object.keys(result.query).length && Object.keys(item.query).length) return null;
          }
          return result;
        }).filter(Boolean);
      } else if (key === "series") {
        if (!Array.isArray(value) && !optionObject(value)) throw new ChartOptionError(where, "계열은 배열 또는 객체여야 합니다.", '예시 [{"type":"line","data":[1,2]}]');
        const items = (Array.isArray(value) ? value : [value]).map((item, index) => {
          const entry = Array.isArray(value) ? where + "[" + index + "]" : where;
          if (!optionObject(item)) throw new ChartOptionError(entry, "계열 객체가 필요합니다.", '예시 {"type":"bar","data":[1,2]}');
          if ((!patch || item.type !== undefined) && (!series.has(item.type) || item.type === "custom")) {
            throw new ChartOptionError(entry + ".type", "사용할 수 없는 계열 유형입니다.", '내장 유형 "line", "bar", "pie", "scatter", "candlestick", "heatmap" 등을 쓰세요.');
          }
          if (item.data != null && !Array.isArray(item.data)) {
            throw new ChartOptionError(entry + ".data", "계열 데이터는 배열이어야 합니다.", "열이나 행으로 구성된 데이터는 dataset.source를 사용하세요.");
          }
          return clean(item, trees.get("series"), entry, key, key);
        });
        output[key] = Array.isArray(value) ? items : items[0];
      } else if (key === "graphic") {
        const tree = trees.get(key);
        const isElement = item => optionObject(item) && typeof item.type === "string";
        const graphic = (item, child) => clean(item, isElement(item) ? tree?.get("elements") : tree, child, key, key);
        output[key] = Array.isArray(value) ? value.map((item, index) => graphic(item, where + "[" + index + "]")) : graphic(value, where);
      } else if (objectComponents.has(key) && value !== null && !optionObject(value) && !Array.isArray(value) &&
                 !(componentBooleans.has(key) && typeof value === "boolean")) {
        warn(where, "객체 또는 객체 배열이 필요합니다. 잘못된 설정을 건너뛰었습니다.");
      } else {
        output[key] = clean(value, trees.get(key), where, key, key);
      }
    }
    return output;
  }

  const options = cleanOption(source, "JSON", Boolean(source.baseOption || source.options));
  const top = options.baseOption ?? options;
  const initialSeries = top.series ?? options.options?.[0]?.series;
  if (!initialSeries || (Array.isArray(initialSeries) && !initialSeries.length)) {
    throw new ChartOptionError(options.baseOption ? "JSON.baseOption.series" : "JSON.series", "표시할 계열이 없습니다.", 'series에 {"type":"line","data":[1,2]}를 추가하세요.');
  }
  for (const [index, item] of (Array.isArray(initialSeries) ? initialSeries : [initialSeries]).entries()) {
    if (!series.has(item.type) || item.type === "custom") {
      const base = top.series ? (options.baseOption ? "JSON.baseOption.series" : "JSON.series") : "JSON.options[0].series";
      const path = Array.isArray(initialSeries) ? base + "[" + index + "]" : base;
      throw new ChartOptionError(path + ".type", "초기 계열 유형이 필요합니다.", '"type":"line"처럼 내장 계열 유형을 지정하세요.');
    }
  }
  const dimensions = {};
  const bounds = {width: [180, 2560], height: [120, 1400], aspectRatio: [0.2, 6]};
  for (const [field, [minimum, maximum]] of Object.entries(bounds)) {
    const value = options[field] ?? top[field];
    const parts = field === "aspectRatio" && typeof value === "string"
      ? /^\s*(\d+(?:\.\d+)?)\s*[:/]\s*(\d+(?:\.\d+)?)\s*$/.exec(value) : null;
    const number = parts ? Number(parts[1]) / Number(parts[2]) : value;
    if (Number.isFinite(number) && number >= minimum && number <= maximum) {
      dimensions[field === "aspectRatio" ? "ratio" : field] = number;
    } else if (value !== undefined) {
      const path = options[field] !== undefined || !options.baseOption ? "JSON." : "JSON.baseOption.";
      warn(path + field, minimum + "–" + maximum + " 범위의 기본 크기 또는 비율을 사용했습니다.");
    }
    delete options[field];
    delete top[field];
  }
  return {options, dimensions, height: dimensions.height, warnings, warningCount};
}

if (typeof module !== "undefined") module.exports = {parseChartJson, validateChartOptions};
