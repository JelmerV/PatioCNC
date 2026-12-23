#!/usr/bin/env node
// The assembled pictures of the gallery's holders (website/gallery/<id>-assembled.png, 765 x 420), drawn from the published project
// files: outlines, holes with their live arrays, depths and lettering. The bits, the collets and the wood are illustrations.
//   npm install --no-save --prefix scripts/gallery-assembled three@0.170.0
//   node scripts/gallery-assembled/render.cjs            # needs Playwright with Chromium
const { chromium } = require("playwright");
const fs = require("fs");
const http = require("http");
const path = require("path");

const ROOT = path.resolve(__dirname, "../..");
const PICTURES = [
  { id: "bit-holder", cam: "-170,270,520" },
  { id: "collet-holder", cam: "170,250,530", wall: "1" },
];
const TYPES = { ".js": "text/javascript", ".mjs": "text/javascript", ".html": "text/html", ".json": "application/json" };

const server = http.createServer((req, res) => {
  const file = path.join(ROOT, decodeURIComponent(new URL(req.url, "http://localhost").pathname));
  const data = file.startsWith(ROOT + path.sep) && fs.existsSync(file) && fs.statSync(file).isFile() && fs.readFileSync(file);
  res.writeHead(data ? 200 : 404, { "content-type": TYPES[path.extname(file)] || "application/octet-stream" });
  res.end(data || "");
});

async function main() {
  if (!fs.existsSync(path.join(__dirname, "node_modules/three"))) throw new Error("three is missing: see the first lines of this file");
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const browser = await chromium.launch({ args: ["--use-gl=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
  try {
    for (const { id, ...view } of PICTURES) {
      const page = await browser.newPage({ viewport: { width: 765, height: 420 } });
      const failed = new Promise((_, no) => page.on("pageerror", no));
      const query = new URLSearchParams({ project: `/website/gallery/${id}.project.json`, ...view });
      await page.goto(`http://127.0.0.1:${server.address().port}/scripts/gallery-assembled/holder.html?${query}`);
      await Promise.race([page.waitForFunction(() => document.title === "ready", null, { timeout: 60000 }), failed]);
      const out = path.join(ROOT, "website/gallery", `${id}-assembled.png`);
      await page.screenshot({ path: out });
      console.log(out);
      await page.close();
    }
  } finally {
    await browser.close();
    server.close();
  }
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
