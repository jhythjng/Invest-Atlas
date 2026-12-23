// Markdown visuals corpus: every case in tests/fixtures/markdown-visuals is
// rendered by the bundled report renderer, read-only (a saved post) and in the
// editor, and must show at least as many charts, diagrams, formulas or images
// as expect.json says, with no error block.
// Usage: cargo build --locked --example verify_rich_report
//        node scripts/verify-markdown-visuals.cjs [renderer] [filter]
// Needs Playwright and Chromium (PLAYWRIGHT_PATH and CHROMIUM are honoured).
const {spawn} = require("node:child_process");
const readline = require("node:readline");
const fs = require("node:fs");
const path = require("node:path");
const {chromium} = require(process.env.PLAYWRIGHT_PATH || "playwright");
const binary = process.argv[2] || "target/debug/examples/verify_rich_report";
const filter = process.argv[3];
const dir = path.join(__dirname, "..", "tests", "fixtures", "markdown-visuals");
const expect = JSON.parse(fs.readFileSync(path.join(dir, "expect.json"), "utf8"));

function start(file, mode) {
  const child = spawn(binary, [file, mode], {stdio: ["ignore", "pipe", "ignore"]});
  const lines = readline.createInterface({input: child.stdout});
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("timeout")), 20000);
    lines.once("line", line => { clearTimeout(timer); resolve({child, url: line.trim()}); });
    child.once("exit", code => reject(new Error("exit " + code)));
  });
}

async function run(browser, mode) {
  const names = Object.keys(expect).filter(n => !filter || n.includes(filter));
  const results = [];
  // Four cases side by side; each has its own renderer and page.
  await Promise.all(Array.from({length: 4}, async () => {
    while (names.length) await one(names.shift());
  }));
  async function one(name) {
    const {child, url} = await start(path.join(dir, name + ".md"), mode);
    const page = await browser.newPage({viewport: {width: 1100, height: 900}});
    const logs = [];
    page.on("console", m => { if (m.type() === "error") logs.push(m.text().slice(0, 160)); });
    page.on("pageerror", e => logs.push("pageerror " + e.message.slice(0, 160)));
    try {
      await page.goto(url);
      await page.locator("#report[data-rendered=true]").waitFor({timeout: 15000});
      await page.waitForTimeout(300);
      const r = await page.evaluate(() => {
        const report = document.querySelector("#report");
        let shown = 0;
        for (const s of report.querySelectorAll("[data-rich]")) {
          if (s.querySelector(".block-error")) continue;
          const chart = s.querySelector("[_echarts_instance_]") ?? (s.querySelector(".chart") && s.querySelector(".chart"));
          if (chart && window.echarts) {
            const instance = window.echarts.getInstanceByDom(chart);
            const series = instance?.getOption()?.series ?? [];
            const points = series.reduce((sum, item) => sum + (Array.isArray(item.data) ? item.data.length : item.data ? 1 : 0), 0) +
              (instance?.getOption()?.dataset?.[0]?.source?.length ?? 0);
            if (!points) continue;
          }
          if (s.querySelector("canvas, svg, .katex, input[type=range], img")) shown++;
        }
        for (const t of report.querySelectorAll("[data-tex]")) {
          if (!t.closest("[data-rich]") && t.querySelector(".katex") && !t.classList.contains("block-error")) shown++;
        }
        for (const s of report.querySelectorAll(":scope > svg, p > svg, p > img")) shown++;
        const errors = [...report.querySelectorAll(".block-error")].map(e => e.textContent.slice(0, 120));
        const warnings = [...report.querySelectorAll(".chart-warnings, .option-warnings, [class*=warning]")].map(e => e.textContent.slice(0, 120));
        const code = [...report.querySelectorAll("pre > code")].filter(c => !c.closest("details")).map(c => (c.className || "plain") + ":" + c.textContent.slice(0, 40).replace(/\s+/g, " "));
        const sources = report.querySelectorAll("details.chart-source").length;
        return {shown, errors, warnings, code, sources};
      });
      results.push({name, expect: expect[name], ...r, logs});
    } catch (e) {
      results.push({name, expect: expect[name], shown: -1, errors: [String(e).slice(0, 120)], warnings: [], code: [], sources: 0, logs});
    }
    await page.close();
    child.kill();
  }
  results.sort((a, b) => a.name.localeCompare(b.name));
  let fail = 0;
  for (const r of results) {
    const ok = r.shown >= r.expect && !r.errors.length;
    if (!ok) fail++;
    if (ok && !process.env.VERBOSE) continue;
    console.log((ok ? "ok  " : "FAIL") + " " + mode + " " + r.name + " shown=" + r.shown + "/" + r.expect +
      (r.errors.length ? " err=" + JSON.stringify(r.errors) : "") +
      (r.code.length ? " code=" + JSON.stringify(r.code) : "") +
      (r.sources ? " sources=" + r.sources : "") +
      (r.warnings.length ? " warn=" + JSON.stringify(r.warnings) : "") +
      (r.logs.length ? " logs=" + JSON.stringify(r.logs.slice(0, 2)) : ""));
  }
  console.log(mode + ": " + (results.length - fail) + " / " + results.length + " cases render");
  return fail;
}

(async () => {
  const browser = await chromium.launch(process.env.CHROMIUM ? {executablePath: process.env.CHROMIUM} : {});
  let fail = 0;
  for (const mode of ["--read-only", "--visual-fixture"]) fail += await run(browser, mode);
  await browser.close();
  process.exit(fail ? 1 : 0);
})().catch(e => { console.error(e); process.exit(1); });
