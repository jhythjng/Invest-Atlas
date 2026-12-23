"use strict";

const assert = require("node:assert/strict");
const {execFileSync, spawn} = require("node:child_process");
const fs = require("node:fs/promises");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const {once} = require("node:events");
const {createInterface} = require("node:readline");
const {chromium} = require(process.env.PLAYWRIGHT_PATH || "playwright");

const [directory, binary, baselineArchive, previousVersion = "0.26.0", currentVersion = "0.27.0"] = process.argv.slice(2);
const fixture = path.resolve(__dirname, "../tests/fixtures/visual-reader.md");
const sizes = [[900,600],[1260,840],[1440,900],[1920,1080],[2560,1440],[3840,2160]];
// The largest sizes of the layout before charts followed the text column: this
// script compares two released versions of that time and does not fit later ones.
const ideal = {
  "sales-line":[960,540], "price-time":[1120,630], "price-candle":[1120,630],
  "sales-bar":[880,660], "sales-horizontal":[880,760], "revenue-pie":[560,560],
  "revenue-donut":[560,560], "scatter-price":[800,600], "sales-heat":[960,720],
  "author-ratio":[720,480], "author-size":[640,280],
};
const manifest = {platform:process.platform, screenshots:[], measurements:[], performance:[], checks:[]};
const children = [];
let browser, server, workspace, markdown;

async function launch() {
  const child = spawn(binary, [fixture, "--visual-fixture", workspace], {stdio:["ignore","pipe","inherit"]});
  children.push(child);
  const lines = createInterface({input:child.stdout});
  const [line] = await once(lines,"line", {signal:AbortSignal.timeout(15000)});
  return new URL(line);
}

async function baseline() {
  assert.ok(baselineArchive, "Pass the baseline source ZIP");
  const files = new Map();
  const types = {js:"text/javascript",css:"text/css",html:"text/html",json:"application/json",svg:"image/svg+xml",woff2:"font/woff2",otf:"font/otf"};
  server = http.createServer((request, response) => {
    const name = new URL(request.url,"http://localhost").pathname.slice(1) || "index.html";
    if (name === "state") {
      response.setHeader("content-type","application/json");
      response.end(JSON.stringify({title:"반도체 공급망 투자 점검",text:markdown,dark:true,scroll:0,readOnly:false,revision:0}));
      return;
    }
    const entry = {"atlas-font.otf":"assets/fonts/Pretendard-Regular.otf","atlas-font-semibold.otf":"assets/fonts/Pretendard-SemiBold.otf"}[name]
      ?? "assets/rich-report/" + name;
    try {
      if (!files.has(entry)) files.set(entry,execFileSync("unzip",["-p",baselineArchive,entry],{maxBuffer:32*1024*1024}));
      response.setHeader("content-type",types[path.extname(name).slice(1)] ?? "application/octet-stream");
      response.end(files.get(entry));
    } catch {
      response.writeHead(404).end();
    }
  });
  server.listen(0,"127.0.0.1");
  await once(server,"listening");
  return new URL("http://127.0.0.1:" + server.address().port + "/");
}

async function open(url, size, embedded = false, nickname = null) {
  const [width,height] = size;
  const context = await browser.newContext({viewport:{width,height}, deviceScaleFactor:1,
    reducedMotion:"reduce", serviceWorkers:"block", acceptDownloads:true});
  await context.route("**/*", async route => {
    const request = route.request();
    if (new URL(request.url()).origin !== url.origin) return route.abort();
    if (!process.env.ATLAS_TEST_VIA_NODE) return route.continue();
    const headers = await request.allHeaders();
    const called = await fetch(request.url(),{
      method:request.method(),
      headers:Object.fromEntries(["origin","content-type"].filter(key => headers[key]).map(key => [key,headers[key]])),
      body:request.postDataBuffer() ?? undefined, signal:AbortSignal.timeout(15000),
    });
    return route.fulfill({status:called.status,headers:Object.fromEntries(called.headers),body:Buffer.from(await called.arrayBuffer())});
  });
  await context.addInitScript(() => {
    window.atlasAuditMessages = [];
    window.ipc = {postMessage: raw => window.atlasAuditMessages.push(JSON.parse(raw))};
  });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  const address = new URL(url);
  if (embedded) address.searchParams.set("embedded","1");
  const started = performance.now();
  try { await page.goto(address.href,{waitUntil:"domcontentloaded",timeout:45000}); }
  catch(error) {
    console.warn("Retrying navigation after",error.message);
    await page.goto(address.href,{waitUntil:"domcontentloaded",timeout:45000});
  }
  await page.locator("#report[data-rendered=true]").waitFor();
  await page.evaluate(() => document.fonts.ready);
  await page.locator("#sales-line .chart svg").waitFor();
  const ready = Math.round(performance.now() - started);
  if (nickname) {
    const cdp = await context.newCDPSession(page);
    const heap = await cdp.send("Runtime.getHeapUsage");
    manifest.performance.push({version:nickname,size,readyMs:ready,jsUsedBytes:heap.usedSize,nodes:await page.locator("#report *").count()});
  }
  return {page, context, errors};
}

async function settle(page) {
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(resolve)))));
}

async function screenshot(page, name, subject) {
  await settle(page);
  await page.screenshot({path:path.join(directory,name),animations:"disabled"});
  manifest.screenshots.push({file:name,subject,viewport:page.viewportSize(),devicePixelRatio:1});
}

async function geometry(page, name) {
  await settle(page);
  return page.evaluate(({names,name}) => {
    const box = node => {
      const rect = node.getBoundingClientRect();
      return {width:Math.round(rect.width),height:Math.round(rect.height),client:node.clientWidth,scroll:node.scrollWidth};
    };
    const charts = Object.fromEntries(names.map(id => {
      const section = document.getElementById(id);
      const chart = section.querySelector(".chart, .pending-chart");
      return [id,{...box(chart),type:section.dataset.chartType,plannedWidth:Number(section.dataset.visualWidth)||null}];
    }));
    return {
      name, viewport:[innerWidth,innerHeight], content:box(document.querySelector("#report")),
      documentWidth:document.documentElement.scrollWidth, font:getComputedStyle(document.querySelector("#report")).fontSize,
      charts, tables:[...document.querySelectorAll(".table-pane")].map(box),
      sections:document.querySelectorAll("#toc-panel a").length,
    };
  },{names:Object.keys(ideal),name});
}

function verify(measurement) {
  assert.ok(measurement.documentWidth <= measurement.viewport[0] + 1, JSON.stringify(measurement));
  for (const [id,[width,height]] of Object.entries(ideal)) {
    const plot = measurement.charts[id];
    assert.ok(plot.width > 0 && plot.width <= width, id + " " + JSON.stringify(plot));
    assert.ok(Math.abs(plot.height - plot.width * height / width) <= 2, id + " " + JSON.stringify(plot));
  }
  assert.ok(measurement.tables[0].width < measurement.tables[1].width);
  assert.ok(measurement.tables[2].width <= 1280 && measurement.tables[2].scroll > measurement.tables[2].client);
}

async function anchor(page, title) {
  const heading = page.getByRole("heading",{name:title,exact:true});
  await heading.evaluate(node => node.scrollIntoView({block:"start"}));
  await settle(page);
}

async function configure(page, appearance = {}) {
  const options = {outline:true, width:"wide", font:20, theme:"dark", outlineWidth:260, lineHeight:1.6, paragraphGap:14,...appearance};
  await page.evaluate(settings => window.atlasReport.configure("view",true,false,settings.font,settings),options);
  await page.locator("#report[data-rendered=true]").waitFor();
}

async function audit() {
  assert.ok(directory && binary && baselineArchive,"Usage: audit-visual-reader.cjs OUTPUT VERIFY_BINARY BASELINE_SOURCE_ZIP");
  await fs.mkdir(directory,{recursive:true});
  workspace = await fs.mkdtemp(path.join(os.tmpdir(),"atlas-visual-"));
  markdown = await fs.readFile(fixture,"utf8");
  browser = await chromium.launch(process.env.CHROMIUM ? {executablePath:process.env.CHROMIUM} : {});
  const oldUrl = await baseline(), currentUrl = await launch();

  for (const [version,url] of [[previousVersion,oldUrl],[currentVersion,currentUrl]]) {
    for (const size of [[1440,900],[3840,2160]]) {
      const {page,context,errors} = await open(url,size,false,version);
      await configure(page);
      const measure = await geometry(page, version + " baseline comparison");
      manifest.measurements.push(measure);
      if (version === currentVersion) verify(measure);
      assert.equal(await page.locator("#source").inputValue(),markdown);
      await anchor(page,"분기 매출과 현금흐름");
      await screenshot(page,version+"-"+size[0]+"-chart.png","동일 문서 · 분기 매출 및 작은 표");
      await anchor(page,"여러 분기의 매출 전망");
      await screenshot(page,version+"-"+size[0]+"-table.png","동일 문서 · 17열 매출 전망");
      assert.deepEqual(errors,[]);
      await context.close();
    }
  }

  const {page,context,errors} = await open(currentUrl,sizes[0],true);
  await configure(page);
  await page.evaluate(() => {
    const text = Array.from(document.querySelectorAll("#report p")).find(p=>p.textContent.startsWith("메모리 공급 능력")).firstChild;
    const range = document.createRange();
    range.setStart(text,0); range.setEnd(text,9);
    const s=getSelection(); s.removeAllRanges(); s.addRange(range);
  });
  await page.locator("#note-add").click();
  await page.locator("#note-memo").fill("공급망 반대 근거 확인");
  await page.locator("#note-save").click();
  await page.waitForFunction(()=>CSS.highlights.get("atlas-notes")?.size===1);
  await page.reload();
  await page.locator("#report[data-rendered=true]").waitFor();
  await page.locator("#note-library").click();
  await page.getByText("공급망 반대 근거 확인",{exact:true}).waitFor();
  await screenshot(page,"research-note.png","재열람한 인용과 연구 메모");
  await page.getByRole("button",{name:"메모 삭제"}).click();
  await page.getByText("아직 저장한 강조나 메모가 없습니다.").waitFor();
  await page.locator("#note-close").click();
  await configure(page);
  manifest.checks.push("quote selection, SQLite note, reopen, highlight, deletion");
  for (const [width,height] of sizes) {
    await page.setViewportSize({width,height});
    const current = await geometry(page,"embedded layout");
    verify(current);
    manifest.measurements.push(current);
  }
  for (const font of [16,20,24,28,36]) {
    await configure(page,{font,theme:font === 28 ? "light" : "dark"});
    assert.equal((await geometry(page,"font " + font)).font,font + "px");
    verify(await geometry(page,"font " + font));
  }
  await configure(page);
  assert.ok(await page.locator("#toc-panel a").count() > 168);
  await page.locator("#toc-panel").getByRole("link",{name:"분기별 추가 근거 14",exact:true}).click();
  await page.waitForFunction(() => document.querySelector("#toc-panel [aria-current=location]")?.textContent === "분기별 추가 근거 14");
  await page.locator("#toc-panel").getByRole("link",{name:"분기별 추가 근거 168",exact:true}).click();
  const final = await page.getByRole("heading",{name:"분기별 추가 근거 168",exact:true}).boundingBox();
  assert.ok(final.y >= 0 && final.y < page.viewportSize().height);
  await screenshot(page,"toc-last-section.png","168번째 절 · 목차에서 이동");
  await anchor(page,"분기 매출과 현금흐름");
  await page.locator("#sales-line .chart svg").waitFor();
  await page.evaluate(() => {
    const chart = echarts.getInstanceByDom(document.querySelector("#sales-line .chart"));
    const position = chart.convertToPixel({seriesIndex:0}, [1,81]);
    const rect = chart.getDom().getBoundingClientRect();
    window.auditChartPoint = [rect.left + position[0],rect.top + position[1]];
  });
  const [x,y] = await page.evaluate(() => window.auditChartPoint);
  await page.mouse.move(x,y);
  await page.waitForFunction(() => document.querySelector("#sales-line svg")?.textContent.includes("억 달러"));
  await screenshot(page,"formatter-hover.png","마우스 오버 · 문자열 템플릿 툴팁");

  const first = page.locator("#sales-line");
  await first.locator(".chart-size-menu summary").click();
  const storedScale = page.waitForResponse(response => response.url().endsWith("chart-view") && response.status() === 200);
  await first.getByLabel("차트 배율").selectOption("75");
  await storedScale;
  const storedRatio = page.waitForResponse(response => response.url().endsWith("chart-view") && response.status() === 200);
  await first.getByLabel("차트 종횡비").selectOption("1:1");
  await storedRatio;
  await page.waitForFunction(() => {
    const el = document.querySelector("#sales-line .chart");
    return el.clientWidth === 720 && Math.abs(el.clientHeight - 720) <= 1;
  });
  await first.getByRole("button",{name:"차트 확대"}).click();
  await page.locator("#reader-enlargement .expanded-chart svg").waitFor();
  await screenshot(page,"chart-enlarged.png","1:1 차트 · 대화형 확대 보기");
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => !document.querySelector("#reader-enlargement").open);
  await page.waitForFunction(() => document.querySelector("#status")?.dataset.error === undefined);
  assert.equal(await page.locator("#source").inputValue(),markdown);
  await context.close();

  const exited = once(children[0],"exit");
  children[0].kill();
  await exited;
  const next = await launch();
  const reopened = await open(next,sizes.at(-1));
  const fresh = reopened.page;
  const adjusted = await geometry(fresh,"persisted view after restart");
  assert.equal(adjusted.charts["sales-line"].width,720);
  assert.ok(Math.abs(adjusted.charts["sales-line"].height - 720) <= 1);
  await fresh.locator("#sales-line .chart-size-menu summary").click();
  const saved = fresh.waitForResponse(response => response.url().endsWith("chart-view") && response.status() === 200);
  await fresh.locator("#sales-line").getByRole("button",{name:"크기 초기화"}).click();
  await saved;
  await fresh.locator("#split").click();
  await fresh.locator("#layout.split").waitFor();
  verify(await geometry(fresh,"split preview"));
  const originalPane = await fresh.locator(".editor").evaluate(node => node.clientWidth);
  await fresh.locator("#split-ratio").fill("60");
  await settle(fresh);
  assert.ok(await fresh.locator(".editor").evaluate(node => node.clientWidth) > originalPane);
  await fresh.locator("#split-sync").check();
  await fresh.locator("#source").evaluate(node => { node.scrollTop = (node.scrollHeight - node.clientHeight) / 2; });
  await fresh.waitForFunction(() => scrollY > 100 && Math.abs(scrollY / (document.scrollingElement.scrollHeight-innerHeight) - .5) < .05);
  await fresh.locator("#split-sync").uncheck();
  await fresh.evaluate(() => window.scrollTo(0,0));
  await screenshot(fresh,"split-preview.png","분할 편집 · 원문과 같은 비율의 미리보기");
  assert.equal(await fresh.locator("#source").inputValue(),markdown);
  assert.equal(await fresh.locator(".block-error").count(),1);
  await fresh.locator("#supply-chain img").evaluate(img => img.decode());
  await fresh.locator("#original-image img").evaluate(img => img.decode());
  assert.ok(await fresh.locator(".katex").count());
  assert.deepEqual(errors,[]);
  assert.deepEqual(reopened.errors,[]);
  manifest.checks.push("all chart ratios and dimensions", "six viewport sizes", "five font sizes",
    "two reader themes", "format string hover", "table overflow and page containment", "long outline",
    "persistent chart size after restart", "interactive expansion and escape", "split rendering, width adjustment and scroll synchronization",
    "invalid block isolation", "Mermaid and formula", "unchanged Markdown");
  await fs.writeFile(path.join(directory,"Visual_Layout_Measurements.json"),JSON.stringify(manifest,null,2));
}

audit().catch(error => { console.error(error); process.exitCode = 1; }).finally(async () => {
  await browser?.close();
  server?.close();
  for (const child of children) child.kill();
  if (workspace) await fs.rm(workspace,{recursive:true,force:true});
});
