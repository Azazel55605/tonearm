// Run from the repo root, a package, or the Docker build. No installed dependencies needed.
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import process from "node:process";

const root = resolve(import.meta.dirname, "..");
const read = (file) => readFileSync(join(root, file), "utf8");
const changes = new Map();

function edit(file, transform) {
  const before = read(file);
  const after = transform(before);
  if (after !== before) changes.set(file, after);
}

function replace(file, pattern, replacement) {
  edit(file, (before) => {
    if (!pattern.test(before)) throw new Error("Missing version field in " + file);
    return before.replace(pattern, replacement);
  });
}

function version(value, key) {
  // SemVer with optional prerelease and build identifiers.
  const match =
    typeof value === "string" &&
    /^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)(?:-([\da-zA-Z-]+(?:\.[\da-zA-Z-]+)*))?(?:\+[\da-zA-Z-]+(?:\.[\da-zA-Z-]+)*)?$/.exec(
      value,
    );
  if (!match || match[1]?.split(".").some((part) => /^0\d+$/.test(part))) {
    throw new Error("Expected a semantic version for " + key + " in versions.json");
  }
  return value;
}

function readVersions() {
  const data = JSON.parse(read("versions.json"));
  const names = ["server", "web", "site", "desktop", "mobile", "design", "shared"];
  for (const name of names) version(data[name], name);
  for (const key of Object.keys(data)) {
    if (![...names, "androidVersionCode", "crates"].includes(key))
      throw new Error("Unknown component: " + key);
  }
  const code = data.androidVersionCode;
  if (!Number.isInteger(code) || code < 1 || code > 2100000000) {
    throw new Error("androidVersionCode must be an integer from 1 to 2100000000");
  }
  if (!data.crates || typeof data.crates !== "object" || Array.isArray(data.crates)) {
    throw new Error("Expected a map of per-crate versions in versions.json");
  }
  return data;
}

function rust(v) {
  replace("Cargo.toml", /^version = "[^"]+"/m, 'version = "' + v.shared + '"');
  const packages = new Map();
  const overrides = new Set(Object.keys(v.crates));
  const members = readdirSync(join(root, "crates")).map((name) => "crates/" + name);
  for (const member of [...members, "apps/tonearm-app/src-tauri"]) {
    const file = member + "/Cargo.toml";
    if (!existsSync(join(root, file))) continue;
    const name = /^name = "([^"]+)"/m.exec(read(file))?.[1];
    if (!name || packages.has(name)) throw new Error("Invalid package in " + file);
    let explicit;
    if (name === "tonearm-app") explicit = v.desktop;
    else if (name === "tonearm-server") explicit = v.server;
    else if (overrides.delete(name)) explicit = version(v.crates[name], name);
    packages.set(name, explicit ?? v.shared);
    replace(
      file,
      /^version(?:\.workspace = true| = "[^"]+")/m,
      explicit ? 'version = "' + explicit + '"' : "version.workspace = true",
    );
  }
  if (overrides.size) throw new Error("Unknown shared crate: " + [...overrides].join(", "));
  // Only local package records change. Never re-resolve third-party dependencies.
  edit("Cargo.lock", (lock) => {
    const missing = new Set(packages.keys());
    const updated = lock.replace(
      /^name = "([^"]+)"(\r?\n)version = "[^"]+"(?!\r?\nsource = )/gm,
      (entry, name, newline) => {
        if (!missing.delete(name)) return entry;
        return 'name = "' + name + '"' + newline + 'version = "' + packages.get(name) + '"';
      },
    );
    if (missing.size)
      throw new Error("Missing local packages in Cargo.lock: " + [...missing].join(", "));
    return updated;
  });
}

function clients(v) {
  for (const [file, value] of [
    ["ui/packages/admin/package.json", v.web],
    ["apps/site/package.json", v.site],
    ["ui/packages/design/package.json", v.design],
    ["apps/tonearm-app/package.json", v.desktop],
    ["apps/tonearm-app/src-tauri/tauri.conf.json", v.desktop],
  ]) {
    replace(file, /^ {2}"version": "[^"]+"/m, '  "version": "' + value + '"');
  }
  // An Android overlay lets both apps share one Tauri crate without ever
  // switching the desktop config back and forth during an Android build.
  const android = "apps/tonearm-app/src-tauri/tauri.android.conf.json";
  // The checked-in overlay also owns the Android ID used by Tauri's JNI bindings.
  const before = read(android);
  const config = JSON.parse(before);
  if (!config.identifier) throw new Error("Missing Android identifier in " + android);
  config.version = v.mobile;
  config.bundle ??= {};
  config.bundle.android ??= {};
  config.bundle.android.versionCode = v.androidVersionCode;
  const output = JSON.stringify(config, null, 2) + "\n";
  if (before.replaceAll("\r\n", "\n") !== output) {
    changes.set(android, output);
  }
  // The stable Arch recipe pins an already published archive. release.sh
  // applies desktop and its matching checksum together after the tag exists.
  replace(
    "packaging/arch/tonearm-git/PKGBUILD",
    /^pkgver=\S+/m,
    "pkgver=" + v.desktop.replaceAll("-", ".") + ".r0.g0000000",
  );
}

function main() {
  const args = process.argv.slice(2);
  if (args.some((arg) => !["--check", "--rust-only"].includes(arg))) {
    throw new Error("Usage: node scripts/versions.mjs [--check] [--rust-only]");
  }
  // Prepare all edits first. Invalid input must not leave a half-updated release.
  const v = readVersions();
  rust(v);
  if (!args.includes("--rust-only")) clients(v);
  if (args.includes("--check") && changes.size) {
    throw new Error("Run pnpm version:sync to update:\n" + [...changes.keys()].join("\n"));
  }
  for (const [file, content] of changes) {
    writeFileSync(join(root, file), content);
    process.stdout.write("Updated " + file + "\n");
  }
}

try {
  main();
} catch (error) {
  process.stderr.write("Tonearm versions: " + error.message + "\n");
  process.exitCode = 1;
}
