/** @file Offline Three.js map comparison. Run from the repository root.
 * @summary Set OPENSCP_SIMCITY_DATA to an installed SimCityData directory.
 * Default output includes the region and all 350x245 city PNGs under cities/.
 * Use --cities-only for plots alone or --artwork-only for the region alone.
 * Keep all extracted resources under ignored tmp/iso. In PowerShell, run
 * @code
 * npm install --prefix tmp/iso --no-save --ignore-scripts three@0.185.1 esbuild@0.25.9 playwright@1.56.1
 * $env:TMP=$env:TEMP=(Resolve-Path tmp/iso).Path
 * $env:PLAYWRIGHT_BROWSERS_PATH="$PWD/tmp/iso/browsers"
 * node tmp/iso/node_modules/playwright/cli.js install chromium --only-shell
 * # Use the same hex group for both commands. Both default to Cape Trinity.
 * cargo run --offline --profile test -p sc-map --example iso_viewer -- c04182e4
 * node probes/region/iso-viewer.mjs c04182e4
 * @endcode
 */
import { createRequire } from "node:module";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { strict as assert } from "node:assert";

const dir = resolve("tmp/iso");
process.env.PLAYWRIGHT_BROWSERS_PATH = resolve(dir, "browsers");
const require = createRequire(resolve(dir, "runner.cjs"));
const { chromium } = require("playwright");
const { build } = require("esbuild");
const bundle = await build({
  entryPoints: ["probes/region/iso-scene.js"], write: false, bundle: true, globalName: "isoViewer",
  nodePaths: [resolve(dir, "node_modules")], alias: { "@": resolve("src") },
});
const group = (process.argv[2] ?? "c2a9c48f").toLowerCase();
assert.match(group, /^[0-9a-f]{8}$/);
const region = resolve(dir, group);
const data = JSON.parse(await readFile(resolve(region, "viewer.json"), "utf8"));
const textures = {};
for (const name of ["height", "ground", "grass", "dirt", "cliff", "sand", "foam"]) {
  textures[name] = await readFile(resolve(region, name + ".png"), "base64");
}
const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] });
try {
  const page = await browser.newPage();
  const errors = [];
  await page.route("**/*", route => route.abort());
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", msg => {
    if (msg.type() === "error") errors.push(msg.text());
    console.log(msg.text());
  });
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  const artworkOnly=process.argv.includes("--artwork-only");
  const citiesOnly=process.argv.includes("--cities-only");
  assert(!(citiesOnly && artworkOnly),"Choose a single output mode");
  const cities=new Set();
  if(!artworkOnly) {
    const {template,cities:plots}=data.staticLayers;
    assert.match(template,/^[A-Za-z0-9_-]+$/);
    for(const {site} of plots) {
      assert.match(site,/^\d+$/);
      cities.add(template+"_"+site+"_Zoom");
    }
    assert.equal(cities.size,plots.length);
    assert(cities.size,"No city plots");
    await mkdir(resolve(region,"cities"),{recursive:true});
  }
  const result = await page.evaluate(input => window.isoViewer.renderIso(input), { data, textures, artworkOnly,citiesOnly });
  assert.deepEqual(errors, []);
  for(const key of cities) assert(Object.hasOwn(result,key),"Missing "+key);
  for (const [name, png] of Object.entries(result)) {
    const city=cities.has(name);
    if(!city) assert(["viewer","viewer-legend","viewer-artwork"].includes(name));
    const bytes = Buffer.from(png.split(",")[1], "base64");
    assert.equal(bytes.readUInt32BE(16), city ? 350 : 1280);
    assert.equal(bytes.readUInt32BE(20), city ? 245 : 720);
    await writeFile(resolve(region,city ? "cities" : ".",name+".png"), bytes);
    console.log(name, bytes.length);
  }
} finally {
  await browser.close();
}
