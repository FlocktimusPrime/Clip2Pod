// Fails when an npm @tauri-apps package and its Rust crate differ in
// major.minor — the check `tauri build` runs, which only happens on a release
// tag. Reads the lock files, so it needs no install.
//
// Pairs: @tauri-apps/api ↔ tauri, @tauri-apps/plugin-X ↔ tauri-plugin-X.
// A package with no counterpart on the other side is skipped.
//
// Usage: node scripts/check-tauri-versions.mjs [repo root]

import { readFileSync } from "node:fs";
import { join } from "node:path";

const root = process.argv[2] ?? ".";

const npm = new Map();
const lock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8"));
for (const [path, pkg] of Object.entries(lock.packages ?? {})) {
  const m = path.match(/^node_modules\/@tauri-apps\/(api|plugin-[\w-]+)$/);
  if (m) npm.set(m[1] === "api" ? "tauri" : `tauri-${m[1]}`, pkg.version);
}

const rust = new Map();
const cargo = readFileSync(join(root, "src-tauri", "Cargo.lock"), "utf8");
for (const m of cargo.matchAll(/^name = "(tauri(?:-plugin-[\w-]+)?)"\r?\nversion = "([^"]+)"/gm)) {
  rust.set(m[1], m[2]);
}

const minor = (v) => v.split(".").slice(0, 2).join(".");
let bad = 0;
for (const [crate, npmVersion] of npm) {
  const rustVersion = rust.get(crate);
  if (!rustVersion) continue;
  const js = crate === "tauri" ? "@tauri-apps/api" : `@tauri-apps/${crate.slice("tauri-".length)}`;
  const ok = minor(rustVersion) === minor(npmVersion);
  if (!ok) bad++;
  console.log(`${ok ? "ok  " : "FAIL"} ${crate} ${rustVersion} : ${js} ${npmVersion}`);
}

if (bad) {
  console.error(
    `\n${bad} Tauri package pair(s) differ in major.minor; \`tauri build\` will refuse to run.` +
      "\nMove the npm package and the Rust crate to the same minor (see `npx tauri info`).",
  );
  process.exit(1);
}
