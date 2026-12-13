"use strict";

// Run against real file URLs with networking disabled. No development server.
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");

const [, , chrome, cli, tmp] = process.argv;
const dist = path.join(tmp, "dist");
const env = { ...process.env, AEVIA_HOME: path.join(tmp, "home") };
delete env.AEVIA_DOCS;
delete env.AEVIA_DOCS_HOME;

function local(cwd, ...args) {
  return execFileSync(cli, ["docs", "--local", ...args], { cwd, env, encoding: "utf8" }).trim();
}

function packageFixture(dir, name) {
  fs.mkdirSync(path.join(dir, "src"), { recursive: true });
  fs.writeFileSync(path.join(dir, "aevia.toml"), '[package]\nname = "demo"\nversion = "1.2.3"\n');
  fs.writeFileSync(path.join(dir, "src", "Api.aev"), [
    "module Demo.Api",
    "## <script>window.pwned=1</script>",
    "##",
    "## ![external](https://example.invalid/image.png)",
    "##",
    "## ```mermaid",
    "## flowchart LR",
    "##   A --> B",
    "## ```",
    `fn ${name}(): Int = 42`,
    "",
  ].join("\n"));
}

async function check(context, file, count, needle) {
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("request", req => {
    if (/^https?:/.test(req.url())) errors.push(req.url());
  });
  const url = pathToFileURL(file).href;
  console.log("Checking", url);
  try {
    await page.goto(url);
    if (needle) assert.ok((await page.locator("body").innerText()).includes(needle), needle);
    if (count) {
      // Check decoded images, including a complete redraw on theme change.
      for (const scheme of ["light", "dark"]) {
        await page.emulateMedia({ colorScheme: scheme });
        await page.waitForFunction(expected => {
          const images = [...document.querySelectorAll("img.mermaid-diagram")];
          return images.length === expected && images.every(img => {
            if (img.dataset.previous === img.src || !img.complete || !img.naturalWidth || !img.naturalHeight) return false;
            const svg = decodeURIComponent(img.src);
            return svg.startsWith("data:image/svg+xml") && svg.includes("<svg") && !svg.includes("Syntax error");
          });
        }, count);
        await page.locator("img.mermaid-diagram").evaluateAll(images => {
          for (const img of images) img.dataset.previous = img.src;
        });
      }
    }
    const links = page.locator('a[href^="#"]:visible');
    if (await links.count()) {
      const anchor = links.first();
      const hash = await anchor.getAttribute("href");
      await anchor.click();
      await page.waitForFunction(h => decodeURIComponent(location.hash) === decodeURIComponent(h)
        && document.getElementById(decodeURIComponent(h.slice(1))) !== null, hash);
    }
    assert.equal(await page.evaluate(() => window.pwned), undefined);
    assert.deepEqual(errors, []);
  } finally {
    await page.close();
  }
}

async function main() {
  const browser = await chromium.launch({ executablePath: chrome });
  try {
    const context = await browser.newContext({ offline: true, colorScheme: "light" });
    for (const lang of ["en", "zh"]) {
      for (const kind of ["architecture", "book", "spec"]) {
        const source = path.join("platform", "manuals", kind, lang);
        const count = kind === "spec" ? 0 : fs.readdirSync(source).filter(f => f.endsWith(".md"))
          .reduce((n, file) => n + (fs.readFileSync(path.join(source, file), "utf8").match(/^```mermaid\s*$/gm) || []).length, 0);
        if (kind === "architecture") assert.ok(count > 0);
        await check(context, local(".", "--section", kind, "--lang", lang), count);
        if (kind !== "spec") {
          await check(context, path.join(dist, `aevia-${kind}-${lang}.html`), count);
          await check(context, path.join(dist, kind, lang, "all.html"), count);
        }
      }
    }
    const app = path.join(tmp, "app");
    packageFixture(app, "local_answer");
    packageFixture(path.join(app, ".aevia/registry/src/owner/demo/1.2.3"), "cached_answer");
    await check(context, local(app, "."), 1, "local_answer");
    await check(context, local(app, "owner/demo@1.2.3"), 1, "cached_answer");
    execFileSync(cli, ["doc", "--out", "api"], { cwd: app, env });
    await check(context, path.join(app, "api/index.html"), 1, "local_answer");
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
