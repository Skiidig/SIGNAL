import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const targetFlag = process.argv.indexOf("--target");
const target = targetFlag === -1 ? "x86_64-pc-windows-msvc" : process.argv[targetFlag + 1];
assert(
  target === "x86_64-pc-windows-msvc" || target === "aarch64-pc-windows-msvc",
  "Unsupported release target: " + target,
);
const output = "src-tauri/release-notices";
const supplemental = "packaging/licenses";
const packageJson = (path) => JSON.parse(readFileSync(path, "utf8"));
const text = (path) => readFileSync(path, "utf8").trim();
const cargo = (args) => execFileSync("cargo", args, { encoding: "utf8", maxBuffer: 32 * 1024 * 1024 });
const fileText = (dir, name) => text(join(dir, name));

function noticeFiles(directory) {
  return readdirSync(directory, { withFileTypes: true })
    .filter((entry) => entry.isFile() && /^(license|licence|copying|notice|copyright|third.party.notices)([._-]|$)/i.test(entry.name))
    .map((entry) => join(directory, entry.name))
    .sort();
}

const runtime = new Set(cargo([
  "tree", "--locked", "-p", "signal", "--target", target,
  "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}",
]).trim().split(/\r?\n/).map((line) => line.replace(/ \(\*\)$/, "")));
const metadata = JSON.parse(cargo(["metadata", "--locked", "--filter-platform", target, "--format-version", "1"]));
const sources = new Map(metadata.packages
  .filter((pkg) => pkg.source?.startsWith("registry+"))
  .map((pkg) => [pkg.name + " v" + pkg.version, pkg]));
const fallback = new Map([
  ["alloc-stdlib v0.3.0", "alloc-stdlib-0.3.0.txt"],
  ["webview2-com v0.39.1", "webview2-rs-0.39.1.txt"],
  ["webview2-com-sys v0.39.1", "webview2-rs-0.39.1.txt"],
]);
const notice = [
  "SIGNAL Windows runtime third-party notices",
  "SIGNAL is MIT-licensed. These notices cover separately licensed components.",
  "The source links identify the exact published source packages, including the",
  "unmodified Mozilla Public License source corresponding to executable code.",
];
let rustCount = 0;

for (const key of [...runtime].sort()) {
  const pkg = sources.get(key);
  if (!pkg && /^signal(?:-core)? v[\d.]+ \(/.test(key)) continue;
  assert(pkg, "Unaccounted runtime package: " + key);
  assert(pkg.license || pkg.license_file, "Missing license declaration: " + key);
  const directory = dirname(pkg.manifest_path);
  const files = new Set(noticeFiles(directory));
  if (pkg.license_file) files.add(resolve(directory, pkg.license_file));
  if (fallback.has(key)) files.add(join(supplemental, fallback.get(key)));
  assert(files.size, "Missing upstream notice for " + key);
  const source = "https://static.crates.io/crates/" + pkg.name + "/" + pkg.name + "-" + pkg.version + ".crate";
  notice.push("", key, "License: " + (pkg.license ?? "See upstream license file"), "Source: " + source,
    ...[...new Set([...files].map(text))]);
  rustCount++;
}

const packages = packageJson("package-lock.json").packages;
const javascript = Object.entries(packages).filter(([path, pkg]) => path && !pkg.dev);
for (const [path, locked] of javascript) {
  const pkg = packageJson(join(path, "package.json"));
  assert.equal(pkg.version, locked.version, path);
  const files = noticeFiles(path);
  assert(pkg.license && files.length, "Missing npm notice for " + pkg.name);
  notice.push("", pkg.name + " " + pkg.version, "License: " + pkg.license, "Package: " + locked.resolved, ...files.map(text));
}

notice.push("", "Microsoft WebView2 Loader (SDK 1.0.3800.47)",
  "Copyright Microsoft Corporation. All rights reserved.",
  "The statically linked loader is Microsoft redistributable code. The separately",
  "installed Evergreen runtime is distributed by Microsoft under its own terms.",
  "https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47",
  "", "Rust standard library",
  "See Rust-COPYRIGHT-library.html and the accompanying Rust license texts.");

mkdirSync(output, { recursive: true });
copyFileSync("LICENSE", join(output, "LICENSE.txt"));
writeFileSync(join(output, "THIRD-PARTY-NOTICES.txt"), notice.join("\n\n") + "\n");
const rustDocs = join(execFileSync("rustc", ["--print", "sysroot"], { encoding: "utf8" }).trim(), "share", "doc", "rust");
copyFileSync(join(rustDocs, "COPYRIGHT-library.html"), join(output, "Rust-COPYRIGHT-library.html"));
for (const file of readdirSync(join(rustDocs, "licenses")).filter((name) => name.endsWith(".txt"))) {
  copyFileSync(join(rustDocs, "licenses", file), join(output, "Rust-" + file));
}
for (const file of readdirSync(supplemental).filter((name) => /^(NSIS-|nsis-|webview2-sdk-)/.test(name))) {
  copyFileSync(join(supplemental, file), join(output, file));
}
for (const name of ["InstrumentSans", "RedHatText", "SplineSansMono"]) {
  const file = "OFL-" + name + ".txt";
  assert.match(fileText("public/fonts", file), /SIL OPEN FONT LICENSE/);
  copyFileSync(join("public/fonts", file), join(output, file));
}
assert(readdirSync(output).some((name) => /^webview2-sdk-.*license/i.test(name)), "Missing Microsoft SDK license");
console.log("Prepared notices for " + rustCount + " locked Rust packages, " + javascript.length
  + " locked npm packages, the installer components, and three bundled fonts.");
