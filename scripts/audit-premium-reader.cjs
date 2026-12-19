// Verify the app's bundled renderer with the same disposable Markdown in both releases.
const assert = require("node:assert/strict");
const {spawn} = require("node:child_process");
const fs = require("node:fs/promises");
const path = require("node:path");
const os = require("node:os");
const readline = require("node:readline");
const {chromium} = require(process.env.PLAYWRIGHT_PATH || "playwright");

const [output, current, baseline] = process.argv.slice(2);
const fixture = path.resolve(__dirname, "../tests/fixtures/premium-reader.md");
const sizes = [[900,600],[1260,840],[1440,900],[1920,1080],[2560,1440],[3840,2160]];
const fontSizes = [16,20,24,28,36];
const results = [];
const workers = [];
const headings = "수요와 재고 사이클";
const report = "#report";
let browser, inputFolder, compareFixture;

async function start(binary) {
  const child = spawn(binary, [compareFixture, "--daily"], {stdio:["ignore","pipe","inherit"]});
  workers.push(child);
  const lines = readline.createInterface({input:child.stdout});
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("Renderer startup timed out")), 15000);
    lines.once("line", line => { clearTimeout(timer); resolve(new URL(line.trim())); });
    child.once("error", error => { clearTimeout(timer); reject(error); });
    child.once("exit", code => { clearTimeout(timer); reject(new Error("Renderer exited " + code)); });
  });
}

async function pageFor(url, embedded) {
  const context = await browser.newContext({
    viewport:{width:1440,height:900}, deviceScaleFactor:1, serviceWorkers:"block", reducedMotion:"reduce",
  });
  await context.route("**/*", async route => {
    const request = route.request();
    if (new URL(request.url()).origin !== url.origin) return route.abort();
    if (!process.env.ATLAS_TEST_VIA_NODE) return route.continue();
    const headers = await request.allHeaders();
    const filtered = Object.fromEntries(["origin","content-type"].filter(name => headers[name]).map(name => [name,headers[name]]));
    const response = await fetch(request.url(), {
      method:request.method(), headers:filtered, body:request.postDataBuffer() ?? undefined,
      signal:AbortSignal.timeout(12000),
    });
    return route.fulfill({status:response.status,headers:Object.fromEntries(response.headers),body:Buffer.from(await response.arrayBuffer())});
  });
  if (embedded) {
    await context.addInitScript(() => {
      window.auditIpc = [];
      window.ipc = {postMessage: raw => window.auditIpc.push(JSON.parse(raw))};
    });
  }
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  await page.goto(url.href);
  await page.locator(report + "[data-rendered=true]").waitFor();
  await page.evaluate(() => document.fonts.ready);
  return page;
}

async function shot(page, file, state) {
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await page.screenshot({path:path.join(output,file),animations:"disabled"});
  results.push({file,state,viewport:page.viewportSize(),cssScale:1});
}

async function set(page, {font=20, width="wide", outline=null, theme="dark", outlineWidth=260, lineHeight=1.6, paragraphGap=14} = {}) {
  await page.evaluate(options => {
    window.atlasReport.configure("view", true, false, options.font, {...options,premium:true});
  }, {font,width,outline,theme,outlineWidth,lineHeight,paragraphGap});
  await page.waitForFunction(() => document.querySelector("#report")?.dataset.rendered === "true");
  await page.evaluate(() => { window.scrollTo({top:0,behavior:"instant"}); });
}

async function jump(page, text, index = 0) {
  await page.locator("#toc-panel").getByRole("link", {name:text,exact:true}).nth(index).click();
  await page.waitForFunction(({text,index}) => {
    const links = Array.from(document.querySelectorAll("#toc-panel a")).filter(el => el.textContent === text);
    return links[index]?.getAttribute("aria-current") === "location";
  }, {text,index});
}

async function run() {
  assert.ok(output && current, "Usage: audit-premium-reader.cjs OUTPUT CURRENT [BASELINE]");
  await fs.mkdir(output,{recursive:true});
  inputFolder = await fs.mkdtemp(path.join(os.tmpdir(),"atlas-reader-fixture-"));
  compareFixture = path.join(inputFolder,"리서치.md");
  // The verification example's localized display title is the same in both released binaries.
  const sample = (await fs.readFile(fixture,"utf8")).replace(/^# .*$/m,"# 일간 투자 리서치");
  await fs.writeFile(compareFixture,sample);
  browser = await chromium.launch(process.env.CHROMIUM ? {executablePath:process.env.CHROMIUM} : {});
  const url = await start(current);
  const embeddedUrl = new URL(url);
  embeddedUrl.searchParams.set("embedded","1");
  const page = await pageFor(embeddedUrl,true);
  const exceptions = [];
  page.on("pageerror",error => exceptions.push(error.message));
  await set(page);
  await page.locator("#toc-panel").waitFor();
  assert.ok(await page.locator("#toc-panel a").count() >= 20);
  assert.equal(await page.locator(".editor").isVisible(),false);
  assert.equal(await page.locator(".appbar").isVisible(),false);
  assert.equal(await page.locator("#report h1:visible").count(),1);
  assert.match(await page.locator(".article-identity h1").innerText(), /투자 리서치/);
  await page.locator(".reader-table").first().waitFor({state:"attached"});
  const geometry = () => page.evaluate(() => {
    const pos = selector => document.querySelector(selector).getBoundingClientRect();
    return {
      toc:pos("#toc-panel").toJSON(), title:pos(".article-identity h1").toJSON(),
      prose:pos("#report > p:not([hidden])").toJSON(), table:pos(".reader-table").toJSON(),
      editor:getComputedStyle(document.querySelector(".editor")).display,
      font:Number.parseFloat(getComputedStyle(document.querySelector("#report")).fontSize),
      overflow:document.documentElement.scrollWidth-innerWidth,
    };
  });
  for (const [width,height] of sizes) {
    await page.setViewportSize({width,height});
    await set(page);
    const g = await geometry();
    assert.ok(g.toc.width >= 180 && g.toc.right < g.title.left, JSON.stringify(g));
    assert.ok(Math.abs(g.title.left-g.prose.left)<1 && Math.abs(g.title.left-g.table.left)<1);
    assert.equal(g.editor,"none");
    assert.ok(g.overflow <= 1);
    assert.ok(g.prose.width <= 72 * g.font + 1);
    if (width === 3840) assert.ok(g.table.width <= 1280);
    await shot(page,`reader-${width}x${height}.png`,"집중 읽기 · 창 크기");
  }

  await page.setViewportSize({width:1440,height:900});
  for (const font of fontSizes) {
    await set(page,{font});
    const g = await geometry();
    assert.equal(g.font,font);
    const hierarchy = await page.locator("#report").evaluate(article =>
      [".article-identity h1", "h2", "h3", "h4"].map(selector =>
        parseFloat(getComputedStyle(article.querySelector(selector)).fontSize)));
    assert.ok(hierarchy.every((value, index) => value >= font && (index === 0 || hierarchy[index - 1] > value)), hierarchy);
    if (font === 36) assert.deepEqual(hierarchy, [46,41,38,37]);
    assert.ok(g.overflow <= 1);
    await shot(page,`type-${font}.png`,"본문 글자 크기");
  }
  let previousMeasure = 0;
  for (const width of ["focus","wide","maximum"]) {
    await set(page,{width});
    const {prose} = await geometry();
    assert.ok(prose.width > previousMeasure);
    previousMeasure = prose.width;
    await shot(page,`width-${width}.png`,"본문 너비");
  }

  await set(page,{theme:"sepia",outlineWidth:330,lineHeight:1.7,paragraphGap:18});
  assert.ok(Math.abs((await geometry()).toc.width-330)<1);
  assert.equal(await page.locator("html").getAttribute("data-sepia"),"");
  await shot(page,"theme-sepia.png","세피아 · 목차 330 CSS px");
  await set(page,{theme:"light"});
  await shot(page,"theme-light.png","라이트 읽기");
  await set(page);

  await page.locator("#toc-panel input").fill("선행 유통");
  assert.equal(await page.locator("#toc-panel a:visible").count(),2);
  const duplicates = page.locator("#toc-panel a:visible");
  assert.notEqual(await duplicates.nth(0).getAttribute("href"),await duplicates.nth(1).getAttribute("href"));
  await jump(page,"선행 유통 지표",1);
  await shot(page,"outline-active.png","장문 중간 · 동명 제목과 현재 목차");
  const active = () => page.evaluate(() => {
    const link = document.querySelector("#toc-panel [aria-current=location]");
    return link ? {location:link.hash, top:document.getElementById(decodeURIComponent(link.hash.slice(1))).getBoundingClientRect().top} : null;
  });
  const beforeReflow = await active();
  await page.evaluate(() => window.atlasReport.configure("view", true, false, 28,
      {width:"focus",outline:null,outlineWidth:260,lineHeight:1.6,paragraphGap:14,theme:"dark",premium:true}));
  await page.waitForFunction(before => {
    const link = document.querySelector("#toc-panel [aria-current=location]");
    const heading = link && document.getElementById(decodeURIComponent(link.hash.slice(1)));
    return link?.hash === before.location && Math.abs(heading.getBoundingClientRect().top - before.top) <= 8;
  }, beforeReflow);
  const dockPosition = await active();
  const dockPreferences = {
    width:"focus", outline:null, outlineWidth:260, lineHeight:1.6, paragraphGap:14,
    theme:"dark", premium:true,
  };
  await page.setViewportSize({width:1440,height:570});
  await page.evaluate(preferences => {
    window.atlasReport.configure("view", true, false, 28, {...preferences, readingSettings:true});
    window.auditIpc.length = 0;
  }, dockPreferences);
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => auditIpc.some(event => event.kind === "close_reading_settings"));
  assert.ok(await page.evaluate(() => auditIpc.every(event => event.kind !== "exit_fullscreen")));
  assert.ok(await page.locator("#report").isVisible());
  assert.deepEqual(await active(), dockPosition);
  await page.evaluate(preferences => {
    window.atlasReport.configure("view", true, false, 28, {...preferences, readingActions:true});
    window.auditIpc.length = 0;
  }, dockPreferences);
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => auditIpc.some(event => event.kind === "close_reader_actions"));
  assert.ok(await page.evaluate(() => auditIpc.every(event => event.kind !== "exit_fullscreen")));
  assert.ok(await page.locator("#report").isVisible());
  assert.deepEqual(await active(), dockPosition);
  await page.setViewportSize({width:1440,height:900});
  await page.evaluate(preferences => {
    window.atlasReport.configure("view", true, false, 28, preferences);
  }, dockPreferences);
  await set(page);
  await page.locator("#toc-panel input").fill("");
  const fold = page.getByRole("button",{name:headings + " 하위 목차"});
  await fold.click();
  assert.equal(await fold.getAttribute("aria-expanded"),"false");
  await fold.click();

  await page.keyboard.press("Control+f");
  await page.getByRole("searchbox",{name:"본문 검색",exact:true}).fill("재고");
  assert.match(await page.locator("#find-count").innerText(), /^1 \/ [0-9]+$/);
  await page.locator("#find-next").click();
  assert.match(await page.locator("#find-count").innerText(), /^2 \/ /);
  await page.locator("#find-prev").click();
  assert.equal(await page.evaluate(() => CSS.highlights.get("atlas-current").size),1);
  await shot(page,"find-results.png","Ctrl+F · 일치 강조 및 이전/다음");
  await page.keyboard.press("Escape");
  assert.equal(await page.locator("#find-bar").isVisible(),false);

  await jump(page,"넓은 표 · 제품군과 지역별 모형");
  const table = page.locator(".reader-table").nth(1);
  const tablePane = table.locator(".table-pane");
  assert.ok(await tablePane.evaluate(el => el.scrollWidth > el.clientWidth));
  assert.equal(await tablePane.locator("th").first().evaluate(el => getComputedStyle(el).position),"sticky");
  assert.equal(await tablePane.locator("td.numeric").first().evaluate(el => getComputedStyle(el).textAlign),"right");
  await table.getByRole("button",{name:"표 확대"}).click();
  await page.locator("#reader-enlargement[open]").waitFor();
  await shot(page,"financial-table.png","숫자 우측 정렬 · 넓은 표 확대");
  await page.keyboard.press("Escape");

  await jump(page,"출하 정상화의 반대 근거");
  const graph = page.locator(".rich-block").filter({has:page.locator(".chart")}).first();
  await graph.locator(".chart svg").waitFor();
  await shot(page,"interactive-chart.png","복합 차트 · ECharts SVG");
  await graph.getByRole("button",{name:"차트 확대"}).click();
  await page.locator("#reader-enlargement .expanded-chart svg").waitFor();
  await shot(page,"chart-enlarged.png","대화형 차트 확대");
  await page.keyboard.press("Escape");

  await jump(page,"가정별 기업가치");
  await page.locator(".calculator output").waitFor();
  const values = page.locator(".calculator input[type=number]");
  const initial = await page.locator(".calculator output").innerText();
  await values.first().fill("175");
  assert.notEqual(await page.locator(".calculator output").innerText(),initial);
  await jump(page,"공급망의 핵심 연결");
  await page.locator(".diagram img").evaluate(img => img.decode());
  await jump(page,"수익성의 민감도");
  assert.ok(await page.locator(".katex").count() >= 2);
  assert.equal(await page.locator(".block-error").count(),0);
  await page.locator("article a[href^='#fn']").first().click();
  await page.getByRole("heading",{name:"출처와 주석"}).waitFor({state:"attached"});
  assert.equal(exceptions.length,0,exceptions.join("\n"));
  await page.keyboard.press("Control+End");
  await page.waitForFunction(() => scrollY + innerHeight >= document.documentElement.scrollHeight - 2);
  await page.keyboard.press("Control+Home");
  await page.waitForFunction(() => scrollY === 0);
  await page.keyboard.press("Control+=");
  assert.ok(await page.evaluate(() => auditIpc.some(event => event.kind === "zoom" && event.step === 2)));
  await page.keyboard.press("Escape");
  assert.ok(await page.evaluate(() => auditIpc.some(event => event.kind === "exit_fullscreen")));

  const standalone = await pageFor(url,false);
  await standalone.evaluate(() => window.atlasReport.configure("view",true,false,20,{width:"wide",outline:true}));
  await standalone.locator("#report[data-rendered=true]").waitFor();
  await shot(standalone,"0.23.0-comparison.png","동일 문서 · 1440×900 · 다크 · 20 CSS px");
  await page.evaluate(() => window.atlasReport.preparePrint());
  await page.waitForFunction(() => auditIpc.some(event => event.kind === "print"));
  assert.equal(await page.locator(".chart-print").count(),2);
  assert.ok(await page.locator(".katex").count() >= 2);
  await page.pdf({path:path.join(output,"Premium_Reader_Sample.pdf"),format:"A4",printBackground:true});
  await page.evaluate(() => window.atlasReport.printDone(true));
  const draftText = "# 초안 미리보기 무결성 검증\n\n변경된 본문을 별도 미리봅니다.";
  const saved = await page.evaluate(async () => (await (await fetch("state")).json()).text);
  await page.evaluate(text => window.atlasReport.previewDraft(text), draftText);
  await page.getByText("변경된 본문을 별도 미리봅니다.", {exact:true}).waitFor();
  assert.equal(await page.evaluate(async () => (await (await fetch("state")).json()).text), saved);
  if (baseline) {
    const before = await pageFor(await start(baseline),false);
    await before.evaluate(() => window.atlasReport.configure("view",true,false,20,{outline:true,wide:false}));
    await before.locator("#report[data-rendered=true]").waitFor();
    assert.equal(await before.locator("#toc-panel").isVisible(),true);
    await shot(before,"0.22.0-comparison.png","동일 문서 · 1440×900 · 다크 · 20 CSS px");
  }
  await fs.writeFile(path.join(output,"Reader_Manifest.json"),JSON.stringify({results,exceptions},null,2)+"\n");
  console.log(results.length + " verified browser captures");
}

run().catch(error => { console.error(error); process.exitCode=1; }).finally(async () => {
  try { await browser?.close(); } finally {
    workers.forEach(worker => worker.kill());
    if (inputFolder) await fs.rm(inputFolder,{recursive:true,force:true});
  }
});
