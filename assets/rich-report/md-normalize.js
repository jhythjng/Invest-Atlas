"use strict";

// Reading aids for Markdown written by people and AI assistants. Nothing here
// runs the text it reads: each function turns a common way of writing a chart,
// diagram or formula into the plain form the renderer already draws. The saved
// Markdown is never changed.

// Fence names people use for the same block.
const fenceAliases = new Map([
  ["echart", "echarts"], ["e-charts", "echarts"], ["apache-echarts", "echarts"],
  ["chart.js", "chartjs"], ["charts", "chart"], ["graph-chart", "chart"],
  ["vegalite", "vega-lite"], ["vl", "vega-lite"],
  ["mermaidjs", "mermaid"], ["mmd", "mermaid"],
  ["tex", "math"], ["katex", "math"], ["latex-math", "math"], ["equation", "math"],
  ["graphviz", "dot"], ["gv", "dot"],
  ["htm", "html"], ["xhtml", "html"],
  ["calc", "calculator"],
]);

function fenceKind(info) {
  const name = /^\s*(?:\{\s*\.)?([\w.+-]+)(?=\s|[{}:]|$)/.exec(info ?? "")?.[1]?.toLowerCase();
  if (!name) return undefined;
  if (name === "chart.js") return "chartjs";
  const plain = name.replace(/[.:]+$/, "");
  return fenceAliases.get(plain) ?? plain;
}

// The words after the fence name, such as `chart line` or `echarts title="매출"`.
function fenceWords(info) {
  return (info ?? "").trim().split(/\s+/).slice(1).join(" ");
}

// A whole report pasted inside one ```markdown fence, as chat apps copy it.
const wrapperOpen = /^[ \t]{0,3}(`{3,}|~{3,})[ \t]*(?:markdown|md|mdx|gfm|commonmark)[ \t]*$/i;
function unwrapDocument(text) {
  if (typeof text !== "string") return text;
  const lines = text.replace(/^\ufeff/, "").split(/\r?\n/);
  let first = 0;
  while (first < lines.length && !lines[first].trim()) first++;
  const opener = wrapperOpen.exec(lines[first] ?? "");
  if (!opener) return text;
  let last = lines.length - 1;
  while (last > first && !lines[last].trim()) last--;
  const closer = /^[ \t]{0,3}(`{3,}|~{3,})[ \t]*$/.exec(lines[last]);
  if (last <= first + 1 || !closer || closer[1][0] !== opener[1][0] || closer[1].length < opener[1].length) {
    return text;
  }
  return lines.slice(first + 1, last).join("\n") + "\n";
}

// JSON as people and assistants actually write it: comments, trailing commas,
// single quotes, bare keys, NaN, non-breaking spaces and, last, typographic
// quotes. Returns JSON text, or null when nothing changed.
function relaxJson(raw, typographic = false) {
  let text = String(raw).replace(/^\ufeff/, "").replace(/[\u200b\u200c\u200d\u2060\ufeff]/g, "")
    .replace(/[\u00a0\u2007\u202f\u3000]/g, " ");
  if (typographic) text = text.replace(/[\u201c\u201d\u201e\u201f\u2033\uff02]/g, '"').replace(/[\u2018\u2019\u201a\u201b\u2032]/g, "'");
  let out = "";
  let i = 0;
  const n = text.length;
  const word = /[A-Za-z_$\u00c0-\uffff][\w$\u00c0-\uffff]*/y;
  while (i < n) {
    const c = text[i];
    if (c === '"' || c === "'") {
      let j = i + 1, body = "";
      while (j < n && text[j] !== c) {
        if (text[j] === "\\" && j + 1 < n) {
          body += text[j + 1] === "'" ? "'" : text[j] + text[j + 1];
          j += 2;
          continue;
        }
        if (text[j] === "\n") break;
        body += c === "'" && text[j] === '"' ? '\\"' : text[j];
        j++;
      }
      if (j >= n || text[j] !== c) return null;
      out += '"' + body + '"';
      i = j + 1;
      continue;
    }
    if (c === "/" && text[i + 1] === "/") {
      while (i < n && text[i] !== "\n") i++;
      continue;
    }
    if (c === "/" && text[i + 1] === "*") {
      const end = text.indexOf("*/", i + 2);
      if (end < 0) return null;
      i = end + 2;
      continue;
    }
    if (c === "#" && /(^|\n)[ \t]*$/.test(out)) {
      while (i < n && text[i] !== "\n") i++;
      continue;
    }
    if (c === ",") {
      let j = i + 1;
      for (;;) {
        while (j < n && /\s/.test(text[j])) j++;
        if (text.startsWith("//", j)) { while (j < n && text[j] !== "\n") j++; continue; }
        if (text.startsWith("/*", j)) { const end = text.indexOf("*/", j + 2); if (end < 0) break; j = end + 2; continue; }
        break;
      }
      if (text[j] === "}" || text[j] === "]") { i++; continue; }
    }
    word.lastIndex = i;
    const match = word.exec(text);
    if (match) {
      const name = match[0];
      if (/^[eE]\d*$/.test(name) && /[\d.]$/.test(out)) {
        out += name;
        i += name.length;
        continue;
      }
      let j = i + name.length;
      while (j < n && /[ \t]/.test(text[j])) j++;
      const previous = out.trimEnd().at(-1);
      if (text[j] === ":" && (previous === "{" || previous === ",")) {
        out += JSON.stringify(name);
      } else if (["NaN", "Infinity", "undefined"].includes(name)) {
        out = out.replace(/[-+]\s*$/, "");
        out += "null";
      } else if (["true", "false", "null"].includes(name)) {
        out += name;
      } else if (name === "True" || name === "False" || name === "None") {
        out += name === "None" ? "null" : name.toLowerCase();
      } else {
        return null;
      }
      i += name.length;
      continue;
    }
    if (c === "+" && /[\d.]/.test(text[i + 1] ?? "")) { i++; continue; }
    out += c;
    i++;
  }
  return out === raw ? null : out;
}

function parseLenient(raw) {
  try { return JSON.parse(raw); } catch { /* try the relaxed forms */ }
  for (const typographic of [false, true]) {
    const relaxed = relaxJson(raw, typographic);
    if (relaxed == null) continue;
    try { return JSON.parse(relaxed); } catch { /* next form */ }
  }
  return undefined;
}

// Several charts in one fence: a JSON array of options, or objects one after
// another. Returns the text of each, or null for a single value.
function splitChartObjects(raw) {
  const text = String(raw).trim();
  const parts = [];
  let depth = 0, start = -1, quote = null;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      if (c === "\\") i++;
      else if (c === quote) quote = null;
      continue;
    }
    if (c === '"' || c === "'") { quote = c; continue; }
    if (c === "/" && text[i + 1] === "/") { while (i < text.length && text[i] !== "\n") i++; continue; }
    if (c === "{" || c === "[") {
      if (depth === 0) start = i;
      depth++;
    } else if (c === "}" || c === "]") {
      depth--;
      if (depth < 0) return null;
      if (depth === 0) parts.push(text.slice(start, i + 1));
    } else if (depth === 0 && !/[\s,;]/.test(c)) {
      return null;
    }
  }
  if (depth !== 0) return null;
  if (parts.length === 1 && parts[0].startsWith("[")) {
    const list = parseLenient(parts[0]);
    if (Array.isArray(list) && list.length > 1 && list.every(item => item && typeof item === "object" && !Array.isArray(item) &&
        ["series", "baseOption", "type", "data", "datasets", "mark", "chart", "option"].some(key => key in item))) {
      return list.map(item => JSON.stringify(item));
    }
    return null;
  }
  return parts.length > 1 && parts.every(part => part.startsWith("{")) ? parts : null;
}

// --- Tables written in a chart fence (CSV, TSV, Markdown) -------------------

function cellNumber(cell) {
  const text = String(cell ?? "").trim().replace(/^[(\s]*|[)\s]*$/g, "");
  if (!text || text === "-" || /^n\/?a$/i.test(text)) return null;
  const negative = /^\(.*\)$/.test(String(cell).trim()) || /^[-−–]/.test(text);
  const digits = text.replace(/^[-−–+]/, "").replace(/[₩$€¥£%,\s]|원|달러|억|조|만|배|x$/g, "");
  if (!/^\d*\.?\d+(?:e[-+]?\d+)?$/i.test(digits)) return undefined;
  const value = Number(digits);
  return negative ? -value : value;
}

function splitRow(line, delimiter) {
  if (delimiter === "|") {
    return line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map(cell => cell.trim());
  }
  const cells = [];
  let cell = "", quoted = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (c === '"') {
      if (quoted && line[i + 1] === '"') { cell += '"'; i++; }
      else quoted = !quoted;
    } else if (c === delimiter && !quoted) {
      cells.push(cell.trim());
      cell = "";
    } else cell += c;
  }
  cells.push(cell.trim());
  return cells;
}

function tableRows(raw) {
  const lines = String(raw).split(/\r?\n/).map(line => line.trim()).filter(line => line && !/^\|?\s*:?-{2,}/.test(line));
  if (lines.length < 2) return null;
  const head = lines[0];
  const delimiter = head.includes("|") ? "|" : head.includes("\t") ? "\t" : head.includes(";") && !head.includes(",") ? ";" : ",";
  const rows = lines.map(line => splitRow(line, delimiter));
  const width = rows[0].length;
  if (width < 2 || rows.some(row => row.length !== width)) return null;
  return rows;
}

const tableKinds = new Set(["line", "bar", "pie", "doughnut", "area", "scatter", "column", "donut", "hbar", "horizontal"]);
function tableChart(raw, words = "") {
  const rows = tableRows(raw);
  if (!rows) return null;
  const [head, ...body] = rows;
  const columns = head.slice(1).map((name, index) => ({name: name || "값 " + (index + 1),
    values: body.map(row => cellNumber(row[index + 1]))}));
  const numeric = columns.filter(column => column.values.every(value => value !== undefined) &&
    column.values.some(value => value !== null));
  if (!numeric.length || body.length < 1) return null;
  const hint = words.toLowerCase().split(/[\s,]+/).find(word => tableKinds.has(word));
  const kind = hint === "column" ? "bar" : hint === "donut" ? "doughnut" :
    hint ?? (body.length > 8 ? "line" : "bar");
  const labels = body.map(row => row[0]);
  const title = /title\s*=\s*["']([^"']+)["']/i.exec(words)?.[1];
  if (kind === "pie" || kind === "doughnut") {
    const column = numeric[0];
    return {...(title ? {title:{text:title}} : {}), series:[{type:"pie", name:column.name,
      ...(kind === "doughnut" ? {radius:["40%", "70%"]} : {}),
      data:labels.map((name, i) => ({name, value:column.values[i]}))}]};
  }
  const horizontal = hint === "hbar" || hint === "horizontal";
  const series = numeric.map(column => ({
    type: kind === "area" ? "line" : horizontal ? "bar" : kind,
    name: column.name,
    data: kind === "scatter" ? column.values.map((value, i) => [cellNumber(labels[i]) ?? i, value]) : column.values,
    ...(kind === "area" ? {areaStyle:{}} : {}),
  }));
  const category = {type:"category", data:labels};
  return {...(title ? {title:{text:title}} : {}), series,
    xAxis: horizontal ? {type:"value"} : kind === "scatter" ? {type:"value"} : category,
    yAxis: horizontal ? category : {type:"value"}};
}

// --- A small YAML reader for chart settings ---------------------------------

function yamlScalar(text) {
  const value = text.trim();
  if (value === "") return null;
  if (/^(['"]).*\1$/.test(value)) return value.slice(1, -1);
  if (/^(?:true|yes)$/i.test(value)) return true;
  if (/^(?:false|no)$/i.test(value)) return false;
  if (/^(?:null|~)$/i.test(value)) return null;
  if (/^[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?$/i.test(value)) return Number(value);
  if (/^[[{]/.test(value)) return yamlFlow(value);
  return value;
}

function yamlFlow(text) {
  const strict = parseLenient(text);
  if (strict !== undefined) return strict;
  const open = text[0], close = open === "[" ? "]" : "}";
  if (!text.endsWith(close)) throw new Error("YAML");
  const items = [];
  let depth = 0, quote = null, cell = "";
  for (const c of text.slice(1, -1)) {
    if (quote) { cell += c; if (c === quote) quote = null; continue; }
    if (c === '"' || c === "'") quote = c;
    if (c === "[" || c === "{") depth++;
    if (c === "]" || c === "}") depth--;
    if (c === "," && depth === 0) { items.push(cell); cell = ""; continue; }
    cell += c;
  }
  if (cell.trim()) items.push(cell);
  if (open === "[") return items.map(yamlScalar);
  const result = {};
  for (const item of items) {
    const at = item.indexOf(":");
    if (at < 0) throw new Error("YAML");
    result[yamlScalar(item.slice(0, at))] = yamlScalar(item.slice(at + 1));
  }
  return result;
}

function parseYaml(raw) {
  const lines = String(raw).split(/\r?\n/)
    .map(line => line.replace(/\s+#.*$/, "").replace(/\t/g, "  "))
    .filter(line => line.trim() && !/^\s*(?:---|\.\.\.)\s*$/.test(line));
  if (!lines.length || lines.length > 4000) return undefined;
  let index = 0;
  const indent = line => /^ */.exec(line)[0].length;
  function block(level) {
    const first = lines[index];
    if (first.trim().startsWith("- ") || first.trim() === "-") {
      const list = [];
      while (index < lines.length && indent(lines[index]) === level && /^\s*-(?:\s|$)/.test(lines[index])) {
        const rest = lines[index].trim().slice(1).trim();
        if (!rest) {
          index++;
          list.push(index < lines.length && indent(lines[index]) > level ? block(indent(lines[index])) : null);
        } else if (/^[^'"[{][^:]*:(?:\s|$)/.test(rest)) {
          lines[index] = " ".repeat(level + 2) + rest;
          list.push(block(level + 2));
        } else {
          list.push(yamlScalar(rest));
          index++;
        }
      }
      return list;
    }
    const map = {};
    while (index < lines.length && indent(lines[index]) === level) {
      const line = lines[index].trim();
      const match = /^("[^"]*"|'[^']*'|[^:]+?)\s*:(?:\s+(.*))?$/.exec(line);
      if (!match) throw new Error("YAML");
      const key = yamlScalar(match[1]);
      index++;
      if (match[2] != null && match[2].trim() !== "") {
        map[key] = yamlScalar(match[2]);
      } else if (index < lines.length && indent(lines[index]) > level) {
        map[key] = block(indent(lines[index]));
      } else if (index < lines.length && indent(lines[index]) === level && /^\s*-(?:\s|$)/.test(lines[index])) {
        map[key] = block(level);
      } else {
        map[key] = null;
      }
    }
    return map;
  }
  try {
    const value = block(indent(lines[0]));
    return index === lines.length ? value : undefined;
  } catch {
    return undefined;
  }
}

// --- Diagrams ----------------------------------------------------------------

// Configuration lines are dropped (the renderer keeps its own safe settings);
// a front-matter title is kept.
function mermaidSource(raw) {
  let text = String(raw).replace(/\r\n?/g, "\n").replace(/^\ufeff/, "");
  text = text.replace(/^[ \t]*%%\{[\s\S]*?\}%%[ \t]*\n?/gm, "");
  const front = /^\s*---[ \t]*\n([\s\S]*?)\n[ \t]*---[ \t]*\n/.exec(text);
  if (front) {
    const title = /^title\s*:\s*(.+)$/m.exec(front[1])?.[1]?.trim().replace(/^(['"])(.*)\1$/, "$2");
    text = (title ? "---\ntitle: " + JSON.stringify(title) + "\n---\n" : "") + text.slice(front[0].length);
  }
  return text.trim() + "\n";
}

// Labels with brackets, colons or other marks must be quoted in Mermaid; AI
// answers often leave them bare. Quotes them so the diagram can be drawn.
function quoteMermaidLabels(text) {
  const head = /^\s*(\w[\w-]*)/.exec(text)?.[1]?.toLowerCase();
  const plain = /^[\w\s\u3131-\u318e\uac00-\ud7a3]*$/;
  const quote = content => '"' + content.trim().replace(/"/g, "#quot;") + '"';
  if (head === "flowchart" || head === "graph") {
    const id = String.raw`(\b[\w\u3131-\u318e\uac00-\ud7a3-]+)`;
    const after = String.raw`(?=\s|;|$|-|=|\.|&|~|<|o\b|x\b)`;
    // Two-character shapes first, then single brackets whose text may itself
    // hold the other kinds of bracket.
    const shapes = [["\\[\\[", "\\]\\]"], ["\\(\\(", "\\)\\)"], ["\\[\\(", "\\)\\]"], ["\\{\\{", "\\}\\}"],
      ["\\[/", "/\\]"], ["\\[", "\\]"], ["\\{", "\\}"], ["\\(", "\\)"]];
    return text.split("\n").map(line => {
      if (/^\s*(?:%%|classDef|class|style|linkStyle|click|subgraph|end\b|direction)/.test(line)) return line;
      let result = line;
      for (const [open, close] of shapes) {
        const closing = close.replace(/\\/g, "");
        const forbidden = "\"\\n" + (closing.length === 1 ? "\\" + closing : "");
        const single = closing.length === 1 ? String.raw`(?![(\[/\\{])` : "";
        const pattern = new RegExp(id + "(" + open + ")" + single + "([^" + forbidden + "]+?)(" + close + ")" + after, "gu");
        result = result.replace(pattern, (whole, name, opener, content, closer) =>
          plain.test(content) || /^".*"$/.test(content.trim()) ? whole : name + opener + quote(content) + closer);
      }
      result = result.replace(new RegExp(id + String.raw`\((?![(\[])((?:[^()"\n]|\([^()"\n]*\))+)\)` + after, "gu"),
        (whole, name, content) => plain.test(content) ? whole : name + "(" + quote(content) + ")");
      return result.replace(/\|([^"|\n]+)\|/g, (whole, content) => plain.test(content) ? whole : "|" + quote(content) + "|");
    }).join("\n");
  }
  if (head === "quadrantchart") {
    return text.split("\n").map(line => line
      .replace(/^(\s*(?:x-axis|y-axis|quadrant-[1-4])\s+)(.+)$/i, (whole, key, rest) => {
        if (/^x-axis|^y-axis/i.test(key.trim())) {
          return key + rest.split(/\s*-->\s*/).map(part => /^".*"$/.test(part) ? part : quote(part)).join(" --> ");
        }
        return /^".*"$/.test(rest) ? whole : key + quote(rest);
      })
      .replace(/^(\s*)([^"\s:][^:\n]*?)(\s*:\s*\[)/, (whole, space, name, rest) =>
        /^(?:title|x-axis|y-axis|quadrant-[1-4])\b/i.test(name) ? whole : space + quote(name) + rest)).join("\n");
  }
  return text;
}

// A plain Graphviz graph (nodes, edges, labels, direction) as a Mermaid flowchart.
function dotToMermaid(raw) {
  const text = String(raw).replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\/|^\s*#[^\n]*/gm, "");
  const graph = /^\s*(?:strict\s+)?(di)?graph\b[^{]*\{([\s\S]*)\}\s*$/i.exec(text);
  if (!graph) return null;
  const directed = Boolean(graph[1]);
  const ids = new Map();
  const labels = new Map();
  const edges = [];
  let direction = "TD";
  const node = name => {
    const key = name.replace(/^"(.*)"$/s, "$1");
    if (!ids.has(key)) ids.set(key, "n" + (ids.size + 1));
    return ids.get(key);
  };
  const attribute = (attrs, key) => new RegExp("\\b" + key + "\\s*=\\s*(\"(?:[^\"\\\\]|\\\\.)*\"|[^,\\]\\s]+)", "i").exec(attrs ?? "")?.[1]?.replace(/^"(.*)"$/s, "$1");
  const id = String.raw`("(?:[^"\\]|\\.)*"|[\w.\u3131-\u318e\uac00-\ud7a3]+)`;
  for (const statement of graph[2].split(/;|\n/).map(part => part.trim()).filter(Boolean)) {
    if (/^(?:subgraph\b.*\{|\{|\})$/.test(statement)) continue;
    const rank = /^rankdir\s*=\s*"?(\w+)"?/i.exec(statement) ?? /^graph\s*\[.*rankdir\s*=\s*"?(\w+)"?/i.exec(statement);
    if (rank) { direction = {LR:"LR", RL:"RL", BT:"BT"}[rank[1].toUpperCase()] ?? "TD"; continue; }
    if (/^(?:node|edge|graph)\s*\[/i.test(statement) || /^\w+\s*=/.test(statement)) continue;
    const attrs = /\[([^\]]*)\]\s*$/.exec(statement)?.[1];
    const body = statement.replace(/\[[^\]]*\]\s*$/, "").trim();
    const chain = body.split(/\s*(?:->|--)\s*/);
    if (!chain.every(part => new RegExp("^" + id + "$", "u").test(part))) {
      if (!body) continue;
      return null;
    }
    if (chain.length === 1) {
      const label = attribute(attrs, "label");
      if (label) labels.set(node(chain[0]), label.replace(/\\n/g, " "));
      else node(chain[0]);
      continue;
    }
    const label = attribute(attrs, "label");
    for (let i = 1; i < chain.length; i++) edges.push([node(chain[i - 1]), node(chain[i]), label]);
  }
  if (!ids.size) return null;
  const quote = value => '"' + String(value).replace(/"/g, "#quot;") + '"';
  const lines = ["flowchart " + direction];
  for (const [name, key] of ids) lines.push("  " + key + "[" + quote(labels.get(key) ?? name) + "]");
  for (const [from, to, label] of edges) {
    lines.push("  " + from + (directed ? " -->" : " ---") + (label ? "|" + quote(label) + "|" : "") + " " + to);
  }
  return lines.join("\n") + "\n";
}

// --- Scripts written inside HTML -------------------------------------------

const chartCall = /\b(?:setOption|newPlot|Plotly\.(?:react|plot)|new\s+Chart|vegaEmbed|ApexCharts)\b|\bseries\s*:|\bdatasets\s*:/;
function htmlChartScripts(html) {
  const scripts = [];
  const pattern = /<script\b([^>]*)>([\s\S]*?)<\/script\s*>/gi;
  let match;
  while ((match = pattern.exec(String(html)))) {
    if (/\bsrc\s*=/i.test(match[1]) || /type\s*=\s*["']?(?:module|text\/template)/i.test(match[1])) continue;
    if (/type\s*=\s*["']?application\/(?:ld\+)?json/i.test(match[1])) {
      scripts.push(match[2]);
      continue;
    }
    if (chartCall.test(match[2])) scripts.push(match[2]);
  }
  return scripts;
}

function htmlSvg(html) {
  const text = String(html).trim();
  return /^<svg[\s>][\s\S]*<\/svg>\s*$/i.test(text) ? text : null;
}

// Mermaid's xychart drawn as a picture keeps a grey box, lays its axis title
// over the numbers and clips long labels. The same data reads as a chart.
function xyValues(text) {
  const inner = /^\[([\s\S]*)\]$/.exec(text.trim());
  if (!inner) return null;
  const items = [];
  const pattern = /\s*(?:"((?:[^"\\]|\\.)*)"|'([^']*)'|([^,]+?))\s*(?:,|$)/gy;
  let match;
  while (pattern.lastIndex < inner[1].length && (match = pattern.exec(inner[1]))) {
    if (match[0] === "") break;
    items.push(match[1] ?? match[2] ?? match[3]);
  }
  return items;
}

function xychartOption(raw) {
  const lines = String(raw).split(/\r?\n/).map(line => line.replace(/%%.*$/, "").trim()).filter(Boolean);
  const head = /^xychart(?:-beta)?(?:\s+(horizontal|vertical))?\s*$/i.exec(lines[0] ?? "");
  if (!head) return null;
  const quoted = /^(?:"((?:[^"\\]|\\.)*)"|([^\s\[\]"]+))/;
  let title, categories, xName, xRange, yName, yRange;
  const series = [];
  for (const line of lines.slice(1)) {
    const word = /^(title|x-axis|y-axis|bar|line)\b\s*(.*)$/i.exec(line);
    if (!word) return null;
    let rest = word[2].trim();
    const key = word[1].toLowerCase();
    if (key === "title") { title = rest.replace(/^"([\s\S]*)"$/, "$1"); continue; }
    let name;
    if (!rest.startsWith("[")) {
      const label = quoted.exec(rest);
      if (label && !/^-?\d/.test(label[0])) {
        name = label[1] ?? label[2];
        rest = rest.slice(label[0].length).trim();
      }
    }
    const range = /^(-?[\d.]+)\s*-->\s*(-?[\d.]+)$/.exec(rest);
    if (key === "x-axis" || key === "y-axis") {
      const values = rest ? xyValues(rest) : null;
      if (rest && !values && !range) return null;
      if (key === "x-axis") { xName = name; categories = values ?? categories; if (range) xRange = [+range[1], +range[2]]; }
      else { yName = name; if (range) yRange = [+range[1], +range[2]]; }
      continue;
    }
    const values = xyValues(rest)?.map(cellNumber);
    if (!values?.length || values.some(value => value == null)) return null;
    series.push({type:key, name, data:values});
  }
  if (!series.length) return null;
  const count = Math.max(...series.map(item => item.data.length));
  const category = {type:"category", data:categories ?? Array.from({length:count}, (_, i) => String(i + 1))};
  if (xName) category.name = xName;
  const value = {type:"value"};
  if (yName) value.name = yName;
  if (yRange) [value.min, value.max] = yRange;
  const horizontal = head[1]?.toLowerCase() === "horizontal";
  const option = {tooltip:{trigger:"axis"}, xAxis:horizontal ? value : category, yAxis:horizontal ? category : value,
    series:series.map(item => item.name ? item : {type:item.type, data:item.data})};
  if (title) option.title = {text:title};
  if (series.some(item => item.name)) option.legend = {};
  return option;
}

// Display maths written without $$, as in LaTeX documents.
const mathEnvironments = "equation|align|alignat|gather|multline|flalign|eqnarray|aligned|gathered|split|cases|matrix|pmatrix|bmatrix|vmatrix|Bmatrix|Vmatrix|array";
const mathEnvironmentStart = new RegExp("^\\\\begin\\{(" + mathEnvironments + ")(\\*?)\\}");

if (typeof module !== "undefined") {
  module.exports = {fenceKind, fenceWords, unwrapDocument, relaxJson, parseLenient, splitChartObjects,
    tableChart, parseYaml, mermaidSource, quoteMermaidLabels, dotToMermaid, htmlChartScripts, htmlSvg,
    mathEnvironmentStart, cellNumber, xychartOption};
}
