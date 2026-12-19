"use strict";
const assert = require("node:assert/strict");
const {spawn} = require("node:child_process");
const {once} = require("node:events");
const {createInterface} = require("node:readline");
const {setTimeout: pause} = require("node:timers/promises");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const {chromium} = require(process.env.PLAYWRIGHT_PATH || "playwright");

async function main() {
  const [binary, minutes = "10"] = process.argv.slice(2);
  assert.ok(binary && Number(minutes) > 0);
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "atlas-reading-session-"));
  const fixture = path.resolve(__dirname, "../tests/fixtures/visual-reader.md");
  const reader = spawn(binary, [fixture, "--visual-fixture", root], {stdio:["ignore","pipe","inherit"]});
  let browser;
  try {
    const [url] = await once(createInterface({input:reader.stdout}), "line", {signal:AbortSignal.timeout(15000)});
    browser = await chromium.launch({executablePath:process.env.CHROMIUM || "/usr/bin/chromium"});
    const page = await browser.newPage({viewport:{width:1440,height:900}, reducedMotion:"reduce"});
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    const cdp = await page.context().newCDPSession(page);
    const start = Date.now(), samples = [];
    let actions = 0, loads = 0;
    while (Date.now()-start < Number(minutes)*60000) {
      if (actions % 40 === 0) {
        await page.goto(url, {waitUntil:"domcontentloaded"});
        await page.locator("#report[data-rendered=true]").waitFor();
        await page.locator("#sales-line .chart svg").waitFor();
        loads++;
      }
      await page.evaluate(i => {
        const headings = document.querySelectorAll("#report h2, #report h3");
        headings[(i*17)%headings.length].scrollIntoView();
      },actions);
      await page.waitForFunction(() => document.querySelector("#report")?.dataset.rendered === "true");
      if (actions % 20 === 0) {
        const heap = await cdp.send("Runtime.getHeapUsage");
        samples.push({elapsedSeconds:Math.round((Date.now()-start)/1000),
          jsHeapBytes:heap.usedSize, mounted:await page.locator(".chart svg").count()});
      }
      if (actions % 8 === 0) await page.setViewportSize(actions % 16 ? {width:1440,height:900} : {width:1024,height:768});
      actions++;
      await pause(1500);
    }
    assert.deepEqual(errors, []);
    assert.ok(samples.every(s=>s.mounted<=24));
    console.log(JSON.stringify({elapsedSeconds:Math.round((Date.now()-start)/1000),actions,loads,errors,samples},null,2));
  } finally {
    reader.kill();
    if (browser) await browser.close();
    await fs.rm(root,{recursive:true,force:true});
  }
}
main().catch(error=>{console.error(error);process.exitCode=1;});
