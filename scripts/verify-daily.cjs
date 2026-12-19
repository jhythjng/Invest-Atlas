// Run after cargo build --example verify_rich_report.
const assert = require("node:assert/strict");
const {spawn} = require("node:child_process");
const {once} = require("node:events");
const fs = require("node:fs/promises");
const path = require("node:path");
const {chromium} = require(process.env.PLAYWRIGHT_PATH || "playwright");

async function panelHighlight(page, name) {
  await page.waitForFunction(expected => document.querySelector("#toc-panel [aria-current]")?.textContent === expected, name);
}

async function main() {
  const app = spawn("target/debug/examples/verify_rich_report", ["tests/fixtures/ai-daily-research.md","--daily"], {stdio:["ignore","pipe","inherit"]});
  let browser;
  try {
    const [announcement] = await once(app.stdout,"data");
    const url = new URL(announcement.toString().trim());
    const screenshots = process.argv[2] || "docs/workstation/screens-0.18.3";
    await fs.mkdir(screenshots,{recursive:true});
    browser = await chromium.launch({executablePath:process.env.CHROMIUM || "/usr/bin/chromium",args:["--no-sandbox","--no-proxy-server"]});
    const context = await browser.newContext({viewport:{width:1360,height:900}});
    const outbound = [], scriptErrors = [];
    await context.route("**/*", async route => {
      const address = route.request().url();
      if (!address.startsWith(url.origin + "/")) {
        outbound.push(address);
        return route.abort();
      }
      const response = await fetch(address, {signal:AbortSignal.timeout(5000)});
      return route.fulfill({status:response.status,headers:Object.fromEntries(response.headers),
        body:Buffer.from(await response.arrayBuffer())});
    });
    const page = await context.newPage();
    page.on("pageerror",error => scriptErrors.push(error.message));
    await page.goto(url.href,{waitUntil:"domcontentloaded"});
    await page.locator("#report[data-rendered=true]").waitFor();
    assert.equal(await page.locator("html[data-reader]").count(),1);
    assert.equal(await page.locator("#report h1").count(),18);
    assert.equal(await page.locator("#report table").count(),18);
    assert.equal(await page.locator("#report .chart svg").count(),8);
    assert.equal(await page.locator("#report .block-error").count(),1);
    for (const label of ["Plotly 이익 추이", "Vega 생산량", "리터럴 매출 차트", "래핑된 고정 숫자", "누적 산업 수요"]) {
      await page.locator("#report .chart svg").getByText(label,{exact:true}).waitFor({state:"visible"});
    }
    for (const label of ["분기별 기대수익률 비교", "기대 수익률 %", "이전 전망", "현재 전망"]) {
      await page.locator("#report .chart svg").getByText(label,{exact:true}).waitFor({state:"visible"});
    }
    assert.equal(await page.locator("#report p code").getByText('{"type":"bar","values":[1]}',{exact:true}).count(),1);
    assert.ok(await page.evaluate(() => !("atlasShouldNotRun" in window)));
    await page.locator(".chart-source").getByText("차트 원본 보기",{exact:true}).click();
    await page.getByText(/"unsupported"/).waitFor({state:"visible"});
    assert.match(await page.locator("#report").textContent(),/window.atlasDynamicCall/);
    assert.match(await page.locator("#report").textContent(),/daily-source-18/);
    assert.equal(await page.locator("#report").getByText("END_REPORT",{exact:true}).count(),0);
    assert.equal(await page.locator("#report a[href='https://example.org/daily/01']").count(),1);
    await page.locator("#toc-panel").getByRole("link",{name:"신흥 기술 일간 점검 18"}).click();
    await page.waitForFunction(() => scrollY > 4500);
    await panelHighlight(page,"신흥 기술 일간 점검 18");
    await page.locator("#toc-panel").getByRole("link",{name:"가온소재 (005930) 공급망 점검"}).click();
    await page.waitForFunction(() => scrollY < 320);
    await page.evaluate(() => window.scrollTo({top:0,behavior:"instant"}));
    await page.waitForFunction(() => scrollY === 0);
    const panel = page.locator("#toc-panel");
    const toggle = page.locator("#toc-toggle");
    const report = page.locator("#report");
    const wide = await panel.boundingBox();
    const article = await report.boundingBox();
    assert.ok(wide.width >= 180 && wide.width <= 220 && wide.x >= article.x + article.width);
    assert.ok(await panel.evaluate(node => parseFloat(getComputedStyle(node).fontSize) >= 14));
    await page.screenshot({path:path.join(screenshots,"Daily-Research-Reader.png")});
    await page.setViewportSize({width:1024,height:768});
    assert.ok((await panel.boundingBox()).width >= 180);
    await toggle.click();
    await panel.waitFor({state:"hidden"});
    assert.ok((await report.boundingBox()).width > 835);
    await page.setViewportSize({width:690,height:630});
    await toggle.click();
    await panel.waitFor({state:"visible"});
    assert.equal(await toggle.getAttribute("aria-expanded"),"true");
    const compact = await panel.boundingBox();
    assert.ok(compact.width >= 200 && compact.width <= 340 && compact.x >= 0 && compact.x + compact.width <= 690);
    assert.ok(compact.y + compact.height <= 630);
    await page.screenshot({path:path.join(screenshots,"Daily-Contents-Compact.png")});
    await panel.getByRole("link",{name:"신흥 기술 일간 점검 18"}).click();
    await panel.waitFor({state:"hidden"});
    assert.equal(await toggle.getAttribute("aria-expanded"),"false");
    await page.waitForFunction(() => scrollY > 4500);
    await page.setViewportSize({width:1360,height:900});
    await panel.waitFor({state:"visible"});
    const state = new URL("state",url);
    const response = await fetch(state, {method:"POST",headers:{"Content-Type":"application/json","Origin":url.origin},body:'{"revision":0,"text":"overwrite"}'});
    assert.equal(response.status,403);
    assert.match((await (await fetch(state)).json()).text,/daily-source-18/);
    const embedded = await context.newPage();
    await embedded.addInitScript(() => window.ipc = {postMessage:raw => (window.events ??= []).push(JSON.parse(raw))});
    url.searchParams.set("embedded",1);
    await embedded.goto(url.href,{waitUntil:"domcontentloaded"});
    await embedded.locator("#report[data-rendered=true]").waitFor();
    const sizes = () => embedded.evaluate(() => Object.fromEntries(
      [".appbar", "#toc-panel", "#report", "#report h1", "#report td", "#source"].map(selector =>
        [selector, parseFloat(getComputedStyle(document.querySelector(selector)).fontSize)]
      )
    ));
    const normal = await sizes();
    assert.equal(normal["#report"],18);
    assert.equal(normal["#report td"],18);
    await embedded.evaluate(() => {
      window.firstChart = document.querySelector("#report .chart");
      window.atlasReport.configure("view", false, false, 24);
    });
    const enlarged = await sizes();
    assert.equal(enlarged["#report"],24);
    assert.equal(enlarged["#report td"],24);
    assert.equal(enlarged["#source"],24);
    assert.ok(enlarged["#report h1"] > normal["#report h1"]);
    assert.equal(enlarged[".appbar"],normal[".appbar"]);
    assert.equal(enlarged["#toc-panel"],normal["#toc-panel"]);
    assert.ok(await embedded.evaluate(() => window.firstChart === document.querySelector("#report .chart")));
    await embedded.evaluate(() => window.atlasReport.configure("view", true, true));
    await embedded.locator("#reading-progress").waitFor();
    assert.ok(await embedded.locator("#reading-progress").evaluate(node => node.value >= 0 && node.value <= 1));
    await embedded.locator("html[data-theme=dark]").waitFor();
    assert.equal((await sizes())["#report"],24);
    await embedded.evaluate(() => window.atlasReport.configure("view", false, false, 18));
    assert.deepEqual(await sizes(),normal);
    const standalone = new URL(url);
    standalone.searchParams.delete("embedded");
    standalone.searchParams.set("font", "14");
    await page.goto(standalone.href,{waitUntil:"domcontentloaded"});
    await page.locator("#report[data-rendered=true]").waitFor();
    assert.equal(await page.locator("#report").evaluate(node => getComputedStyle(node).fontSize),"14px");
    await embedded.locator("#report a[href='https://example.org/daily/01']").click();
    assert.ok(await embedded.evaluate(() => window.events.some(e => e.kind === "follow" && e.url === "https://example.org/daily/01")));
    await embedded.locator("#report a[href='atlas://telegram/1']").click();
    assert.ok(await embedded.evaluate(() => window.events.some(e => e.kind === "follow" && e.url === "atlas://telegram/1")));
    await embedded.keyboard.press("Control+v");
    const pasteCount = () => embedded.evaluate(() => window.events.filter(e => e.kind === "paste").length);
    assert.equal(await pasteCount(),1);
    await embedded.keyboard.press("Control+f");
    await embedded.locator("#find-query").focus();
    await embedded.keyboard.press("Control+v");
    await embedded.evaluate(() => window.dispatchEvent(new KeyboardEvent("keydown", {code:"KeyV",key:"v",ctrlKey:true})));
    assert.equal(await pasteCount(),1);
    const exits = () => embedded.evaluate(() => window.events.filter(e => e.kind === "exit_fullscreen").length);
    await embedded.keyboard.press("Escape");
    assert.equal(await exits(), 0);
    await embedded.evaluate(() => window.atlasReport.configure("view", false, true));
    await embedded.evaluate(() => window.dispatchEvent(new KeyboardEvent("keydown", {key:"Escape"})));
    assert.equal(await exits(), 0);
    await embedded.keyboard.press("Escape");
    assert.equal(await exits(), 1);
    await embedded.evaluate(() => window.atlasReport.configure("view", false, false));
    await embedded.keyboard.press("Escape");
    assert.equal(await exits(), 1);
    await embedded.locator("#toc-toggle").click();
    assert.ok(await embedded.evaluate(() => window.events.some(event => event.kind === "outline" && typeof event.visible === "boolean")));
    assert.deepEqual(outbound,[]);
    assert.deepEqual(scriptErrors,[]);
    console.log("One saved document with 18 sections, 18 tables and 8 offline charts. Verified responsive contents, heading navigation, grouped inline JSON, source preservation, paste handoff, fullscreen Escape, and independent report font size.");
  } finally {
    await browser?.close();
    app.kill();
  }
}
main().catch(error=>{console.error(error);process.exitCode=1});
