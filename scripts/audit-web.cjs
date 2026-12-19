// Capture the bundled report renderer from disposable fixtures over local loopback only.
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { createHash } = require("node:crypto");
const fs = require("node:fs/promises");
const path = require("node:path");
const readline = require("node:readline");
const { chromium } = require(process.env.PLAYWRIGHT_PATH || "playwright");

const [output, binary = "target/debug/examples/verify_rich_report"] = process.argv.slice(2);
const bounds = [
  [900, 600], [1024, 768], [1260, 840], [1440, 900],
  [1920, 1080], [2560, 1440], [3840, 2160],
];
const hashes = new Map();
const manifest = [];
const structure = [];
const failures = [];
const metrics = [];
const blocked = [];
const errors = [];
let child;
let browser;

async function run() {
  assert.ok(output, "Usage: node scripts/audit-web.cjs OUTPUT [RENDERER_BINARY]");
  for (const folder of ["02_Main_Pages", "04_Interactions", "05_Responsive"]) {
    await fs.mkdir(path.join(output, folder), { recursive: true });
  }
  child = spawn(binary, [], { stdio: ["ignore", "pipe", "inherit"] });
  const lines = readline.createInterface({ input: child.stdout });
  const url = await new Promise((resolve, reject) => {
    const timeout = setTimeout(() => reject(Error("Renderer startup timed out")), 15000);
    lines.once("line", line => { clearTimeout(timeout); resolve(line.trim()); });
    child.once("error", error => { clearTimeout(timeout); reject(error); });
    child.once("exit", code => { clearTimeout(timeout); reject(Error("Renderer exited " + code)); });
  });
  const origin = new URL(url).origin;
  assert.equal(new URL(url).hostname, "127.0.0.1");
  const launch = process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {};
  browser = await chromium.launch(launch);
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1,
    serviceWorkers: "block", reducedMotion: "reduce",
  });
  await context.route("**/*", async route => {
    const request = route.request();
    if (new URL(request.url()).origin !== origin) {
      blocked.push(request.resourceType());
      return route.abort();
    }
    if (!process.env.ATLAS_TEST_VIA_NODE) return route.continue();
    const headers = await request.allHeaders();
    const selected = Object.fromEntries(["origin", "content-type"].filter(name => headers[name]).map(name => [name, headers[name]]));
    const response = await fetch(request.url(), {
      method: request.method(), headers: selected, body: request.postDataBuffer() ?? undefined,
      signal: AbortSignal.timeout(10000),
    });
    return route.fulfill({
      status: response.status, headers: Object.fromEntries(response.headers),
      body: Buffer.from(await response.arrayBuffer()),
    });
  });
  const page = await context.newPage();
  page.setDefaultTimeout(8000);
  page.on("pageerror", () => errors.push("Uncaught renderer exception"));
  await page.goto(url);
  const report = page.locator("#report");
  const ready = async () => {
    await page.locator("#report[data-rendered='true']").waitFor();
    await page.evaluate(async () => {
      await document.fonts.ready;
      await Promise.all(Array.from(document.querySelectorAll("#report img")).map(image => image.decode()));
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    });
    assert.equal(await page.locator(".block-error").count(), 0);
  };
  const inspect = () => page.evaluate(() => {
    const rect = el => {
      const b = el.getBoundingClientRect();
      return [b.x, b.y, b.width, b.height].map(n => Math.round(n * 10) / 10);
    };
    const selector = ["main", "article", "nav", "header", "section", "h1", "h2", "h3", "a",
      "button", "input", "textarea", "select", "table", ".chart", ".diagram", "output", "details",
      "[role='status']", "[role='alert']"].join(",");
    const elements = Array.from(document.querySelectorAll(selector)).slice(0, 500).map((el, index) => {
      const style = getComputedStyle(el);
      const box = rect(el);
      const visible = box[2] > 0 && box[3] > 0 && style.visibility !== "hidden";
      const isControl = /^(BUTTON|INPUT|TEXTAREA|SELECT|A)$/.test(el.tagName);
      const name = el.getAttribute("aria-label") || el.getAttribute("title") || (isControl || /^H[123]$/.test(el.tagName) ? el.textContent : "");
      return {
        id: el.id || "element-" + index,
        role: el.getAttribute("role") || ({ A: "link", TEXTAREA: "textbox", INPUT: el.type, SELECT: "combobox" }[el.tagName]) || el.localName,
        name: name.trim().slice(0, 180), bounds: box, visible, enabled: !el.matches(":disabled,[aria-disabled=true]"),
        font_css_px: parseFloat(style.fontSize), color: style.color, background: style.backgroundColor,
        overflow: [style.overflowX, style.overflowY],
        scrollable: [el.scrollWidth > el.clientWidth + 2, el.scrollHeight > el.clientHeight + 2],
        text_truncated: style.textOverflow === "ellipsis",
        occluded: isControl && visible && box[0] + box[2] / 2 >= 0 && box[0] + box[2] / 2 < innerWidth &&
          box[1] + box[3] / 2 >= 0 && box[1] + box[3] / 2 < innerHeight &&
          !el.contains(document.elementFromPoint(box[0] + box[2] / 2, box[1] + box[3] / 2)),
        visible_in_viewport: visible && box[0] + box[2] > 0 && box[1] + box[3] > 0 && box[0] < innerWidth && box[1] < innerHeight,
      };
    });
    const rootOverflow = document.documentElement.scrollWidth - innerWidth;
    const candidates = elements.filter(el => el.visible_in_viewport && !el.text_truncated &&
      el.role === "button" && el.scrollable[0] && el.overflow[0] === "hidden")
      .map(el => "가로 잘림 후보 · " + el.name);
    for (const el of elements.filter(el => el.occluded && el.enabled && el.name && /^(button|search|textbox)$/.test(el.role))) {
      candidates.push("다른 요소가 입력 위치를 가리는 후보 · " + el.name);
    }
    const header = document.querySelector(".appbar");
    const headerBounds = header.getBoundingClientRect();
    for (const el of elements.filter(el => /^(h1|h2|h3)$/.test(el.role) && el.visible_in_viewport)) {
      if (scrollY === 0 && el.bounds[1] >= 0 && el.bounds[1] < headerBounds.bottom &&
          el.bounds[1] + el.bounds[3] > headerBounds.bottom) {
        candidates.push("고정 헤더 가림 후보 · " + el.name);
      }
    }
    if (rootOverflow > 2) candidates.push("문서 전체 가로 스크롤 · " + rootOverflow + " CSS px");
    const article = document.querySelector("#report");
    if (article.clientWidth < 360 && innerWidth >= 900) candidates.push("본문 너비 · " + article.clientWidth + " CSS px");
    return {
      viewport_css: [innerWidth, innerHeight], device_scale: devicePixelRatio,
      text_css_px: parseFloat(getComputedStyle(article).fontSize), scroll_offset: [scrollX, scrollY],
      elements, candidates,
    };
  });
  const capture = async (id, folder, purpose, action, locator) => {
    try {
      await action();
      await ready();
      const frame = await inspect();
      const image = await (locator || page).screenshot({ animations: "disabled", scale: "device" });
      const hash = createHash("sha256").update(image).digest("hex");
      let file = hashes.get(hash);
      if (!file) {
        file = folder + "/" + id + ".png";
        await fs.writeFile(path.join(output, file), image);
        hashes.set(hash, file);
      }
      const saved = {
        id, file, purpose, actual_pixels: [image.readUInt32BE(16), image.readUInt32BE(20)],
        css_size: frame.viewport_css, body_font_css_px: frame.text_css_px,
        device_scale: frame.device_scale, screenshot_sha256: hash,
        source: locator ? "Chromium component" : "Chromium viewport",
      };
      manifest.push(saved);
      structure.push({ capture_id: id, screenshot: file, ...frame });
      frame.candidates.forEach(candidate => metrics.push({ id, file, candidate }));
    } catch (error) {
      // No Playwright error dumps or private runtime paths in an export.
      const reason = error.name === "TimeoutError" ? "동작 또는 렌더링 확인 시간 초과" : "동작의 기본 검증에 실패했습니다.";
      failures.push({ id, purpose, reason });
      console.error(id, String(error).split("\n")[0]);
    }
  };
  const interaction = (id, purpose, action, locator) => capture(id, "04_Interactions", purpose, action, locator);
  const main = "02_Main_Pages";
  const wide = "05_Responsive";
  await ready();
  await capture("web-report-split", main, "Markdown 편집기와 리포트 표시", async () => {
    await page.locator("#source").waitFor({ state: "visible" });
    assert.equal(await page.locator(".chart svg").count(), 1);
    assert.equal(await page.locator(".diagram img").count(), 1);
    assert.ok(await page.locator(".katex").count() >= 2);
    assert.ok(await page.locator("#report table").count() > 0);
  });
  await interaction("web-report-read", "분할 편집에서 읽기로 전환", async () => {
    await page.locator("#split").click();
    await page.locator("#source").waitFor({ state: "hidden" });
  });
  await interaction("web-toc-open", "목차 열기", async () => {
    const toggle = page.locator("#toc-toggle");
    if (await toggle.getAttribute("aria-expanded") === "true") {
      await toggle.click();
      await page.locator("#toc-panel").waitFor({ state: "hidden" });
    }
    await toggle.click();
    await page.locator("#toc-panel").getByRole("link").first().waitFor();
  });
  await interaction("web-toc-jump", "목차에서 본문 이동", async () => {
    await page.locator("#toc-panel").getByRole("link").last().click();
    await page.waitForFunction(() => window.scrollY > 0);
  });
  await interaction("web-search", "재고 관련 문구 검색", async () => {
    await page.locator("#find-toggle").click();
    await page.locator("#find-query").fill("재고");
    await page.locator("#find-query").press("Enter");
  });
  const chart = page.locator(".chart").first();
  await interaction("web-chart-hover", "실제 그래프 데이터 포인트의 툴팁", async () => {
    await page.evaluate(() => scrollTo(0, 0));
    const toc = page.locator("#toc-toggle");
    if (await toc.getAttribute("aria-expanded") === "true") await toc.click();
    const close = page.locator("#find-close");
    if (await close.isVisible()) await close.click();
    const point = await chart.evaluate(node => echarts.getInstanceByDom(node).convertToPixel({ seriesIndex: 0 }, [1, 29]));
    await chart.hover({ position: { x: point[0], y: point[1] } });
    await page.waitForFunction(() => {
      const instance = echarts.getInstanceByDom(document.querySelector(".chart"));
      return instance.getViewOfComponentModel(instance.getModel().getComponent("tooltip"))._tooltipContent.isShow();
    });
  }, chart);
  await interaction("web-chart-legend", "범례 토글과 계열 숨기기", async () => {
    await chart.locator("svg text").filter({ hasText: /^영업이익률$/ }).first().click();
    assert.equal(await chart.evaluate(el => echarts.getInstanceByDom(el).getOption().legend[0].selected["영업이익률"]), false);
  });
  await interaction("web-calculator", "계산기 입력으로 실시간 값 변경", async () => {
    const value = page.getByRole("spinbutton", { name: "주당순이익 (원)", exact: true });
    await value.fill("5000");
    await page.locator("output").first().getByText(/60,000/).waitFor();
  }, page.locator(".calculator").first());
  await interaction("web-dark", "다크 테마 전환", async () => {
    await page.locator("#theme").click();
    await page.evaluate(() => scrollTo(0, 0));
  });
  for (const [width, height] of bounds) {
    await capture(`web-${width}x${height}`, wide, "문서 읽기 반응형 크기", async () => {
      await page.setViewportSize({ width, height });
      await page.evaluate(() => scrollTo(0, 0));
    });
  }
  for (const font of [16, 18, 24, 28]) {
    await capture("web-reader-f" + font, wide, "본문 글자 크기 " + font + " CSS px", async () => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.evaluate(size => {
        window.atlasReport.configure("view", true, false, size);
        scrollTo(0, 0);
      }, font);
      await page.waitForFunction(size => parseFloat(getComputedStyle(document.querySelector("#report")).fontSize) === size, font);
    });
  }
  await interaction("web-full-document", "긴 문서 전체", async () => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.evaluate(() => scrollTo(0, 0));
  }, report);
  const pdf = await page.pdf({ printBackground: true, format: "A4" });
  assert.equal(pdf.subarray(0, 5).toString(), "%PDF-");
  await fs.writeFile(path.join(output, "04_Interactions/web-report.pdf"), pdf);

  await fs.writeFile(path.join(output, "Capture_Manifest.json"), JSON.stringify({
    version: 1, renderer: "Chromium and bundled InvestmentAtlas report", captured_at: new Date().toISOString(),
    captures: manifest, failures, blocked_external_requests: blocked.length, renderer_errors: errors,
  }, null, 2));
  await fs.writeFile(path.join(output, "UI_Structure.json"), JSON.stringify(structure, null, 2));
  const rows = manifest.map(shot => `- ${shot.purpose} · [${shot.id}](${shot.file})`).join("\n");
  await fs.writeFile(path.join(output, "User_Flows.md"), "# 웹 리포트 조작\n\n" + rows + "\n");
  const issues = metrics.map(({ id, file, candidate }) => `- 검토 후보 \`${id}\` · ${candidate} · [화면](${file})`);
  failures.forEach(({ id, reason }) => issues.push(`- 실행 실패 \`${id}\` · ${reason}`));
  await fs.writeFile(path.join(output, "Detected_Issues.md"), "# Chromium 자동 검사\n\n" + (issues.join("\n") || "감지 항목이 없습니다.") + "\n");
  await fs.writeFile(path.join(output, "README.md"), `# InvestmentAtlas 대화형 리포트 검토\n\n합성 리포트를 오프라인 에셋으로 렌더링했습니다. 성공 ${manifest.length}개, 실패 ${failures.length}개, 고유 PNG ${hashes.size}개입니다. 외부 요청 ${blocked.length}건을 차단했습니다. 이 검토는 Chromium에서 실행하며 Windows WebView2 실제 구동은 별도 확인 대상입니다.\n\n[조작 동선](User_Flows.md) · [검토 후보](Detected_Issues.md)\n`);
  console.log(`Chromium scenarios: ${manifest.length} passed, ${failures.length} failed, ${hashes.size} PNGs`);
  if (failures.length || errors.length || blocked.length) process.exitCode = 1;
}

run().catch(error => { console.error(error); process.exitCode = 1; }).finally(async () => {
  await browser?.close();
  child?.kill();
});
