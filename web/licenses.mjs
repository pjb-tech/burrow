// Prints an HTML section with the license of every npm package that ends up inside Burrow's window
// (production dependencies only). release.yml adds it to THIRD-PARTY-LICENSES.html next to cargo-about's Rust list.
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { join } from "node:path";

const lock = JSON.parse(readFileSync(new URL("./package-lock.json", import.meta.url), "utf8"));
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const out = ['<h2 id="npm">Window (npm packages)</h2>'];
const missing = [];
for (const [path, p] of Object.entries(lock.packages)) {
  if (!path || p.dev || p.devOptional) continue;
  const dir = new URL(`./${path}/`, import.meta.url).pathname;
  const file = existsSync(dir) && readdirSync(dir).find((f) => /^(licen[cs]e|copying)/i.test(f));
  if (!file) missing.push(path);
  const name = path.replace(/^.*node_modules\//, "");
  out.push(`<h3>${esc(name)} ${esc(p.version)} (${esc(p.license ?? "see text")})</h3>`);
  out.push(`<pre>${esc(file ? readFileSync(join(dir, file), "utf8") : "No license file shipped; license: " + (p.license ?? "unknown"))}</pre>`);
}
if (missing.length) console.error(`no license file in: ${missing.join(", ")}`);
console.log(out.join("\n"));
