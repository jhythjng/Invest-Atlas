"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const {spawn} = require("node:child_process");
const {createInterface} = require("node:readline");
const {once} = require("node:events");
const {chromium} = require(process.env.PLAYWRIGHT_PATH || "playwright");

async function main() {
  const root = await fs.mkdtemp(path.join(os.tmpdir(),"atlas-quote-"));
  const file = path.join(root,"test.md");
  const paragraph = "수요가 회복되어도 재고 감소 속도를 확인한다.";
  const browser = await chromium.launch({executablePath:process.env.CHROMIUM || "/usr/bin/chromium"});
  let worker;
  async function open(body) {
    if (worker) { const stop=once(worker,"exit"); worker.kill(); await stop; }
    await fs.writeFile(file,body);
    worker=spawn(process.argv[2],[file,"--visual-fixture",root]);
    const [url]=await once(createInterface({input:worker.stdout}),"line",{signal:AbortSignal.timeout(15000)});
    const page=await browser.newPage();
    await page.goto(url);
    await page.locator("#report[data-rendered=true]").waitFor();
    return page;
  }
  try {
    let page=await open("# 투자 가설\n\n"+paragraph);
    await page.locator("#report p").last().evaluate(p=>{
      const range=document.createRange();range.selectNodeContents(p.firstChild);
      getSelection().removeAllRanges();getSelection().addRange(range);
    });
    await page.locator("#note-add").click();await page.locator("#note-memo").fill("반증 조건");
    await page.locator("#note-save").click();await page.waitForFunction(()=>CSS.highlights.get("atlas-notes")?.size===1);
    await page.close();
    page=await open("# 새 제목\n\n새 단락입니다.\n\n"+paragraph);
    assert.equal(await page.evaluate(()=>CSS.highlights.get("atlas-notes").size),1);
    await page.close();
    page=await open("# 새 제목\n\n"+paragraph+"\n\n"+paragraph);
    assert.equal(await page.evaluate(()=>CSS.highlights.get("atlas-notes").size),0);
    await page.locator("#note-library").click();
    await page.getByText("반증 조건",{exact:true}).waitFor();
    assert.ok(await page.getByRole("button",{name:"위치 확인 필요"}).isDisabled());
    console.log("PASS: selection, memo persistence, unique reattachment, ambiguous quotation retained without highlight");
  } finally {
    if(worker)worker.kill();await browser.close();await fs.rm(root,{recursive:true,force:true});
  }
}
main().catch(error=>{console.error(error);process.exitCode=1;});
