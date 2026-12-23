// Run after building the verify_rich_report example. Requires Playwright and Chromium.
const assert = require("node:assert/strict");
const {spawn} = require("node:child_process");
const {once} = require("node:events");
const http = require("node:http");
const fs = require("node:fs/promises");
const path = require("node:path");
const {chromium} = require(process.env.PLAYWRIGHT_PATH || "playwright");

const screenshots = process.argv[2] || "docs/workstation/screens-0.14.0";
const logdir = process.argv[3] || screenshots;
const fence = (kind, json) => "\n```" + kind + "\n" + JSON.stringify(json, null, 2) + "\n```\n";
const xAxis = {type: "category", data: ["A", "B", "C", "D"]};
const yAxis = {type: "value"};
const bars = (type, data, extra = {}) => ({name: type, type, data, ...extra});
const columns = [
  {series: bars("line", [8, 9, 12, 15]), xAxis, yAxis},
  {series: bars("bar", [8, 9, 12, 15]), xAxis, yAxis},
  {series: [bars("bar", [8, 9, 12, 15], {stack:"a"}), {...bars("bar", [4, 5, 3, 7], {stack:"a"}), name:"second"}], xAxis, yAxis},
  {series: bars("pie", [{name:"소재",value:40}, {name:"장비",value:20}, {name:"기타",value:40}], {radius:["40%","65%"]})},
  {series: bars("line", [11, 5, 8, 16], {areaStyle:{opacity:0.3}}), xAxis, yAxis},
  {series: [bars("bar", [8, 9, 12, 15]), bars("line", [11, 5, 8, 16])], xAxis, yAxis},
  {series: [bars("bar", [8, 9, 12, 15]), bars("line", [11, 5, 8, 16], {yAxisIndex:1})], xAxis, yAxis:[yAxis, {type:"value",position:"right"}]},
  {series: bars("candlestick", [[30,35,29,36],[35,34,32,37],[34,38,33,40],[38,41,36,42]]), xAxis, yAxis},
  {series: bars("scatter", [[1,2],[2,5],[4,8],[6,7]]), xAxis:{type:"value"}, yAxis},
  {series: bars("heatmap", [[0,0,18],[0,1,33],[1,0,31],[1,1,39]]), xAxis, yAxis:{type:"category",data:["고객 A","고객 B"]}, visualMap:{min:10,max:40,show:false}},
  {series: bars("waterfall", [{name:"기초",value:10,total:true},{name:"유입",value:13},{name:"유출",value:-30},{name:"기말",value:-7,total:true}]), yAxis},
];

async function main() {
  const app = spawn("target/debug/examples/verify_rich_report", [], {stdio:["ignore","pipe","inherit"]});
  let browser;
  try {
    const [data] = await once(app.stdout, "data");
    const url = data.toString().trim();
    const origin = new URL(url).origin;
    const state = new URL("state", url);
    browser = await chromium.launch({executablePath: process.env.CHROMIUM || "/usr/bin/chromium", args:["--no-sandbox"]});
    const context = await browser.newContext({viewport:{width:1550,height:1000}, acceptDownloads:true});
    await context.grantPermissions(["clipboard-read", "clipboard-write"], {origin});
    const unwanted = [], browserErrors = [];
    await context.route("**/*", async route => {
      const request = route.request();
      const address = request.url();
      if (!address.startsWith(origin + "/")) {
        unwanted.push(address);
        return route.abort();
      }
      if (!process.env.ATLAS_TEST_VIA_NODE) return route.continue();
      const headers = await request.allHeaders();
      const relay = {};
      for (const name of ["origin","content-type"]) if (headers[name]) relay[name] = headers[name];
      const response = await fetch(address, {method:request.method(),headers:relay,
        body:request.postDataBuffer() ?? undefined,signal:AbortSignal.timeout(20000)});
      return route.fulfill({status:response.status,headers:Object.fromEntries(response.headers),
        body:Buffer.from(await response.arrayBuffer())});
    });
    const page = await context.newPage();
    page.on("pageerror", error => browserErrors.push(error.message));
    const rendered = () => page.locator("#report[data-rendered=true]").waitFor();
    const input = page.locator("#source");
    const save = async () => {
      await page.locator("#status").getByText("자동 저장됨", {exact:true}).waitFor().catch(async () => {
        throw Error(await page.locator("#status").textContent());
      });
    };
    const errors = () => page.locator(".block-error").allTextContents();
    await fs.mkdir(screenshots, {recursive:true});
    await fs.mkdir(logdir, {recursive:true});
    assert.equal((await fetch(origin + "/state")).status, 404);
    assert.equal((await fetch(state, {method:"POST", headers:{"Content-Type":"application/json", Origin:"https://invalid.test"}, body:'{"revision":0,"text":"x"}'})).status, 403);
    const rejectedHost = await new Promise((resolve, reject) => {
      http.get(state, {headers:{Host:"invalid.test"}}, response => {
        response.resume();
        resolve(response.statusCode);
      }).on("error", reject);
    });
    assert.equal(rejectedHost, 404);
    await page.goto(url);
    await rendered();
    assert.deepEqual(await errors(), []);
    await page.locator(".footnote-ref a").click();
    await page.locator(".footnote-item").getByText(/예시 원문 4쪽/).waitFor();
    await page.locator(".footnote-backref").click();
    assert.equal(await page.locator(".chart svg").count(),1);
    assert.equal(await page.locator(".diagram img").count(),1);
    await page.locator(".diagram img").evaluate(img => img.decode());
    const diagramLabels = await page.locator(".diagram img").evaluate(img => {
      const svg = new TextDecoder().decode(Uint8Array.from(atob(img.src.split(",")[1]), char => char.charCodeAt(0)));
      const parsed = new DOMParser().parseFromString(svg, "image/svg+xml");
      return Array.from(parsed.querySelectorAll("text"), node => node.textContent.replace(/\s+/g, ""));
    });
    assert.ok(diagramLabels.includes("원료조달"), diagramLabels.join(", "));
    assert.equal(await page.locator(".katex").count(),3);
    assert.match(await page.locator("output").first().textContent(), /51,600/);
    await page.getByRole("slider", {name:"주당순이익 (원) 슬라이더"}).evaluate(slider => {
      slider.value = "4600";
      slider.dispatchEvent(new Event("input", {bubbles:true}));
    });
    assert.equal(await page.getByRole("spinbutton", {name:"주당순이익 (원)", exact:true}).inputValue(), "4600");
    assert.match(await page.locator("output").first().textContent(), /55,200/);
    await page.getByRole("spinbutton", {name:"주당순이익 (원)", exact:true}).fill("5000");
    assert.match(await page.locator("output").first().textContent(), /60,000/);
    await page.screenshot({path:path.join(screenshots,"Interactive-Split.png")});
    await page.getByRole("button", {name:"읽기 보기"}).click();
    await page.getByRole("button", {name:"다크 모드"}).click();
    await page.waitForTimeout(300);
    await rendered();
    await page.locator(".calculator").scrollIntoViewIfNeeded();
    await page.screenshot({path:path.join(screenshots,"Calculator-Dark.png")});
    await page.getByRole("button", {name:"라이트 모드"}).click();
    await page.getByRole("button", {name:"분할 편집"}).click();
    await page.evaluate(() => scrollTo(0,0));
    await page.waitForTimeout(300);
    await rendered();
    console.log("Offline chart, Mermaid, inline and block math, real-time calculation, theme and split view: OK");

    const chart = page.locator(".chart").first();
    const item = await chart.evaluate(node => {
      const chart = echarts.getInstanceByDom(node);
      const p = chart.convertToPixel({seriesIndex:0}, [1, 29]);
      return p;
    });
    await chart.hover({position:{x:item[0], y:item[1]}});
    await page.waitForFunction(() => {
      const chart = echarts.getInstanceByDom(document.querySelector(".chart"));
      const model = chart.getModel().getComponent("tooltip");
      const view = chart.getViewOfComponentModel(model);
      return view._tooltipContent.isShow();
    });
    await chart.locator("svg text").filter({hasText:/^영업이익률$/}).first().click();
    assert.equal(await chart.evaluate(el => echarts.getInstanceByDom(el).getOption().legend[0].selected["영업이익률"]), false);
    await chart.evaluate(el => echarts.getInstanceByDom(el).dispatchAction({type:"dataZoom",start:15,end:85}));
    assert.equal(await chart.evaluate(el => echarts.getInstanceByDom(el).getOption().dataZoom[0].start),15);
    for (const [name, regex] of [["PNG", /\.png$/], ["SVG", /\.svg$/]]) {
      const download = page.waitForEvent("download");
      await page.getByRole("button",{name,exact:true}).click();
      const attachment = await download;
      assert.match(attachment.suggestedFilename(), regex);
      const asset = await fs.readFile(await attachment.path());
      if (name === "PNG") assert.equal(asset.subarray(1,4).toString(),"PNG");
      else {
        assert.match(asset.toString(), /^<svg\b/);
        assert.equal(await page.evaluate(text => new DOMParser().parseFromString(text,"image/svg+xml").querySelector("parsererror")?.textContent ?? "",asset.toString()),"");
      }
    }
    console.log("Chart hover, legend toggle, zoom state and both file exports: OK");

    await page.getByRole("button",{name:"데이터 편집"}).click();
    const removeRows = page.getByRole("button",{name:"차트 데이터 행 삭제",exact:true});
    const rowCount = await removeRows.count();
    await page.getByRole("button",{name:"행 추가",exact:true}).click();
    assert.equal(await removeRows.last().textContent(),"×");
    await removeRows.last().click();
    assert.equal(await removeRows.count(),rowCount);
    await page.getByRole("textbox",{name:"데이터 1",exact:true}).fill("38");
    await page.screenshot({path:path.join(screenshots,"Chart-Data-Editor.png")});
    await page.getByRole("button",{name:"블록 적용"}).click();
    await save();
    const savedChart = await (await fetch(state)).json();
    assert.match(savedChart.text, /"data": \[\s*38,\s*36,/);
    assert.match(savedChart.text, /\| 계약 가격 \|/);
    await page.getByRole("button",{name:"코드 수정"}).nth(1).click();
    await page.locator("#block-source").fill("sequenceDiagram\n  participant A as 공급사\n  participant B as 고객사\n  A->>B: 소재 납품");
    await page.getByRole("button",{name:"블록 적용"}).click();
    await save();
    assert.match((await (await fetch(state)).json()).text, /sequenceDiagram/);
    await page.getByRole("button",{name:"전체 복사"}).click();
    assert.match(await page.evaluate(() => navigator.clipboard.readText()), /sequenceDiagram/);
    const stale = await fetch(state, {method:"POST",headers:{"Content-Type":"application/json",Origin:origin},body:'{"revision":0,"text":"stale"}'});
    assert.equal(stale.status,409);
    console.log("Code-block edits, data edits, exact source copy, autosave and stale revision rejection: OK");

    const allCharts = "# 차트 유형\n\n수식 \\(x + y\\)\n"
      + columns.map((spec,i) => "\n## 유형 " + (i+1) + fence("echarts", spec)).join("")
      + "\n```mermaid\nerDiagram\nSUPPLIER ||--o{ PRODUCT : supplies\n```\n";
    page.once("dialog", dialog => dialog.accept());
    await page.locator("#markdown-file").setInputFiles({name:"charts.md",mimeType:"text/markdown",buffer:Buffer.from(allCharts)});
    await page.waitForFunction(n => document.querySelectorAll(".chart svg").length === n, columns.length);
    await save();
    assert.deepEqual(await errors(), []);
    assert.equal(await page.locator(".katex").count(), 1);
    await page.locator(".diagram img").evaluate(img => img.decode());
    assert.equal((await (await fetch(state)).json()).text, allCharts);
    console.log("All eleven requested chart forms and whole-file Markdown import: OK");

    const png = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aN3sAAAAASUVORK5CYII=", "base64");
    const svg = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="160" height="40"><rect width="100" height="40" fill="blue"/><script>window.atlasTest = 1</script></svg>');
    const readTest = "# 이미지\n\n본문\n";
    await input.fill(readTest);
    await page.locator("#image-file").setInputFiles({name:"fixture.png",mimeType:"image/png",buffer:png});
    await page.waitForFunction(() => document.querySelector("article img")?.naturalWidth > 0);
    await save();
    await page.locator("#image-file").setInputFiles({name:"fixture.svg",mimeType:"image/svg+xml",buffer:svg});
    await page.waitForFunction(() => document.querySelectorAll("article img").length === 2);
    await page.locator('article img[alt="fixture.svg"]').evaluate(img => img.decode());
    assert.equal(await page.evaluate(() => window.atlasTest), undefined);
    await save();
    assert.match((await (await fetch(state)).json()).text, /data:image\/svg\+xml;base64/);
    console.log("Offline PNG and SVG insertion, safe image rendering and source persistence: OK");

    const invalid = [
      "# 오류 검증",
      fence("echarts", {series:bars("bar",[1]),tooltip:{formatter:"function(value){return value}"}}),
      "\n```mermaid\n%%{init:{}}%%\nflowchart LR\nA-->B\n```\n",
      fence("calculator", {variables:{x:{value:2,min:1,max:3}},outputs:[{label:"오류",expression:"window.alert(x)"}]}),
      fence("echarts", columns[0]),
    ].join("\n");
    await input.fill(invalid);
    // A script formatter and Mermaid settings are left out and the rest is
    // drawn; only the unsafe expression is refused.
    await page.waitForFunction(() => document.querySelectorAll(".chart svg").length === 2 && document.querySelector(".diagram img"));
    assert.equal(await page.locator(".block-error").count(),1);
    await save();
    const charts = JSON.parse(await fs.readFile("tests/fixtures/echarts-compat.json","utf8"));
    const donutTemplate = {
      title:{text:"테스트 비중", unsupportedDesign:"extra"},
      tooltip:{trigger:"item", formatter:"{b}: {c}억 달러 ({d}%)"},
      series:[{type:"pie",radius:["34%","57%"],data:[{name:"컴퓨팅",value:62},{name:"전력",value:38}],
        label:{show:true,formatter:"${c}"}}]
    };
    const chartFixture = option => fence("echarts",option);
    const fixtureTitles = ["주간 추세", "세계 인구", "유입 채널", "강수량과 기온", "제품별 판매량", "자본 지출 시나리오", "로그 스케일 비교"];
    const fixtureDoc = charts.map(({option}, index) => "## " + fixtureTitles[index] + chartFixture(option)).join("\n")
      + "\n## formatter 템플릿\n" + chartFixture(donutTemplate);
    await input.fill(fixtureDoc);
    await page.waitForFunction(count => document.querySelectorAll(".chart svg").length === count, charts.length + 1, {timeout:10000})
      .catch(async error => {
        throw new Error("ECharts fixture blocks: " + JSON.stringify(await errors()), {cause:error});
      });
    await save();
    assert.deepEqual(await errors(), []);
    const sampleChart = page.locator(".chart").nth(5);
    await sampleChart.locator("svg").getByText("SCENARIO",{exact:true}).waitFor();
    assert.equal(await sampleChart.evaluate(panel => echarts.getInstanceByDom(panel).getOption().animation), true);
    await sampleChart.locator("svg").getByText("기준선",{exact:true}).waitFor();
    await sampleChart.locator("svg").getByText("평균선",{exact:true}).waitFor();
    await sampleChart.locator("svg").getByText("56%",{exact:true}).waitFor();
    const donut = page.locator(".chart").last();
    await donut.locator("svg").getByText("$62",{exact:true}).waitFor();
    await donut.evaluate(panel => echarts.getInstanceByDom(panel).dispatchAction({type:"showTip",seriesIndex:0,dataIndex:0}));
    await donut.locator("svg").getByText("컴퓨팅: 62억 달러 (62%)",{exact:true}).waitFor();
    await page.locator(".rich-block").last().locator(".chart-notices summary").click();
    await page.getByText("JSON.title.unsupportedDesign",{exact:true}).waitFor();
    await page.setViewportSize({width:1010,height:900});
    await page.waitForFunction(() => echarts.getInstanceByDom(document.querySelectorAll(".chart")[5])?.getOption().legend[0].orient === "vertical");
    await page.setViewportSize({width:1550,height:1000});
    await page.waitForFunction(() => echarts.getInstanceByDom(document.querySelectorAll(".chart")[5])?.getOption().legend[0].orient === "horizontal");
    await page.getByRole("heading",{name:"자본 지출 시나리오"}).evaluate(heading => heading.scrollIntoView({block:"start"}));
    await page.screenshot({path:path.join(screenshots,"ECharts-Compatibility.png")});
    await page.locator(".rich-block").last().getByRole("button",{name:"데이터 편집"}).click();
    await page.getByRole("textbox",{name:"데이터 1",exact:true}).fill(JSON.stringify({name:"컴퓨팅",value:65}));
    await page.getByRole("button",{name:"블록 적용"}).click();
    await save();
    const savedFixture = (await (await fetch(state)).json()).text;
    assert.match(savedFixture, /unsupportedDesign/);
    assert.match(savedFixture, /"value": 65/);
    console.log("ECharts documentation fixtures and investment-letter composites: chart labels, markers, formatter SVG tooltip, responsive transitions, diagnostics and lossless source edit OK");
    assert.deepEqual(browserErrors,[]);
    console.log("Malformed JSON options, Mermaid directives and unsafe expressions isolated: OK");

    await input.fill(await fs.readFile("docs/research/interactive-report-example.md","utf8"));
    await page.waitForFunction(() => document.querySelectorAll(".chart svg").length === 1 && !!document.querySelector(".diagram img"));
    await save();
    await page.getByRole("button",{name:"읽기 보기"}).click();
    await page.evaluate(() => {window.print = () => {window.atlasPrint = true;};});
    await page.getByRole("button",{name:"PDF 출력"}).click();
    await page.waitForFunction(() => window.atlasPrint === true);
    await page.locator(".chart-print").evaluate(img => img.decode());
    await page.pdf({path:path.join(logdir,"Interactive-Report-Sample.pdf"),preferCSSPageSize:true,printBackground:true});
    const inside = await context.newPage();
    await inside.addInitScript(() => {
      window.atlasEvents = [];
      window.ipc = {postMessage: message => window.atlasEvents.push(JSON.parse(message))};
    });
    await inside.goto(new URL("?embedded=1", url).href);
    await inside.locator("#report[data-rendered=true]").waitFor();
    await inside.locator(".chart svg").first().waitFor();
    await inside.evaluate(() => window.atlasReport.configure("split", true));
    await inside.locator("#source").waitFor({state:"visible"});
    const duplicate = "# 반도체 소재 · 증설과 수급 점검\n\n## 검증할 지표\n\n원문 보존을 확인합니다.\n";
    await inside.locator("#source").fill(duplicate);
    await inside.locator("#report h1[data-duplicate-title]").waitFor({state:"attached"});
    assert.equal(await inside.locator("#report h1[data-duplicate-title]").isVisible(),false);
    assert.equal(await inside.locator("#source").inputValue(),duplicate);
    const longTitle = "공급망과 설비투자 전망 ".repeat(28);
    const header = Array.from({length:24}, (_, index) => "항목 " + (index + 1));
    const wideMarkdown = "# " + longTitle + "\n\n| " + header.join(" | ") +
      " |\n| " + header.map(() => "---").join(" | ") +
      " |\n| " + header.map(() => "1234567890").join(" | ") + " |\n";
    await inside.setViewportSize({width:760,height:680});
    await inside.evaluate(() => window.atlasReport.configure("split",true,false,28,{wide:false,outline:false}));
    await inside.locator("#source").fill(wideMarkdown);
    await inside.locator("#report table td.numeric").first().waitFor({state:"visible"});
    assert.ok(await inside.evaluate(() => {
      const table = document.querySelector("#report .table-pane");
      return table.scrollWidth > table.clientWidth &&
        document.documentElement.scrollWidth <= innerWidth + 1 &&
        parseFloat(getComputedStyle(document.querySelector("#report h1")).fontSize) === 39;
    }));
    await inside.setViewportSize({width:1360,height:900});
    await inside.evaluate(() => window.atlasReport.configure("split",true,false,18,{outline:null,wide:false}));
    console.log("Narrow split view keeps a long title and a wide numeric table within the document, at 28px: OK");


    await inside.locator("#source").fill("## 내장 리포트 문자열 템플릿" + chartFixture(donutTemplate));
    await inside.locator(".chart svg").getByText("$62",{exact:true}).waitFor();
    await inside.locator(".chart").evaluate(panel => echarts.getInstanceByDom(panel).dispatchAction({type:"showTip",seriesIndex:0,dataIndex:0}));
    await inside.locator(".chart svg").getByText("컴퓨팅: 62억 달러 (62%)",{exact:true}).waitFor();
    await inside.screenshot({path:path.join(screenshots,"ECharts-Tooltip-Dark.png")});
    await inside.locator(".chart-notices summary").click();
    await inside.getByText("JSON.title.unsupportedDesign",{exact:true}).waitFor();
    console.log("Embedded and standalone paths render the same formatter text and option diagnostics: OK");
    const big = ["# 대용량 분석", "", "- [ ] 체크리스트", "",
      "<details>", "<summary>확인 근거</summary>", "", "표시 근거입니다.", "", "</details>", "",
      "```svg{id=flow-asset}", '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 40"><rect width="120" height="40" fill="blue"/></svg>', "```", ""];
    for (let index = 1; index <= 167; index++) {
      big.push("## 분석 " + index, "", "고객 수요와 재고를 함께 비교합니다. ".repeat(6), "");
      if (index % 4 === 1) big.push(fence("echarts{id=chart-" + index + "}", columns[0]));
    }
    await inside.locator("#source").fill(big.join("\n"));
    await inside.waitForFunction(() => document.querySelectorAll(".rich-block").length === 43);
    await inside.locator(".chart svg").first().waitFor();
    const initialCharts = await inside.locator(".chart svg").count();
    assert.ok(initialCharts <= 6, initialCharts);
    await inside.getByText("확인 근거",{exact:true}).click();
    await inside.getByText("표시 근거입니다.",{exact:true}).waitFor({state:"visible"});
    await inside.locator("#flow-asset img").evaluate(img => img.decode());
    await inside.getByRole("checkbox",{name:"체크리스트"}).check();
    await inside.waitForFunction(() => document.querySelector("#source").value.includes("- [x] 체크리스트"));
    await inside.waitForFunction(() => window.atlasEvents.some(event => event.kind === "dirty" && !event.value));
    await inside.getByRole("button",{name:"목차",exact:true}).click();
    await inside.locator("#toc-panel").getByRole("link",{name:"분석 165",exact:true}).click();
    await inside.locator("#chart-165 svg").waitFor();
    await inside.waitForFunction(() => window.atlasEvents.some(event => event.kind === "scroll" && event.y > 10000));
    const widthBefore = await inside.locator("#chart-165").evaluate(node => node.clientWidth);
    await inside.setViewportSize({width:1110,height:850});
    await inside.waitForFunction(width => document.querySelector("#chart-165")?.clientWidth !== width, widthBefore);
    for (let index = 1; index <= 165; index += 4) {
      const chartId = "chart-" + index;
      await inside.locator("#" + chartId).evaluate(node => node.scrollIntoView());
      await inside.locator("#" + chartId + " svg").waitFor();
    }
    const retainedCharts = await inside.locator(".chart svg").count();
    assert.ok(retainedCharts <= 24, retainedCharts);
    console.log("Embedded renderer: fenced attributes, SVG, collapsible analysis, editable checklist, TOC, scroll events and lazy loading. "
      + initialCharts + "/42 charts initially mounted and " + retainedCharts + " retained after scrolling through 167 sections.");
    assert.deepEqual(unwanted,[]);
    console.log("PDF output contains the rendered report; no remote resource requests: OK");
  } finally {
    await browser?.close();
    app.kill();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
