import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import process from "node:process";
import { test } from "node:test";

const root = resolve(import.meta.dirname, "..");
const app = "apps/tonearm-app/src-tauri";
const versions = {
  server: "1.2.3",
  web: "2.3.4",
  site: "2.4.0",
  desktop: "3.4.5",
  mobile: "4.5.6",
  androidVersionCode: 76543,
  design: "5.6.7",
  shared: "6.7.8",
  crates: { "tonearm-engine": "7.8.9-rc.1" },
};

function fixture(t, rustOnly = false) {
  const dir = mkdtempSync(join(tmpdir(), "tonearm-versions-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const files = [
    "scripts/versions.mjs",
    "Cargo.toml",
    "Cargo.lock",
    app + "/Cargo.toml",
    ...readdirSync(join(root, "crates")).map((name) => "crates/" + name + "/Cargo.toml"),
  ];
  if (!rustOnly)
    files.push(
      "apps/site/package.json",
      "apps/tonearm-app/package.json",
      app + "/tauri.conf.json",
      app + "/tauri.android.conf.json",
      "ui/packages/admin/package.json",
      "ui/packages/design/package.json",
      "packaging/arch/tonearm/PKGBUILD",
      "packaging/arch/tonearm-git/PKGBUILD",
    );
  for (const file of files) {
    mkdirSync(dirname(join(dir, file)), { recursive: true });
    copyFileSync(join(root, file), join(dir, file));
  }
  const read = (file) => readFileSync(join(dir, file), "utf8");
  const save = (data) => writeFileSync(join(dir, "versions.json"), JSON.stringify(data));
  save(versions);
  return {
    dir,
    read,
    save,
    json: (file) => JSON.parse(read(file)),
    run: (...args) =>
      spawnSync(process.execPath, ["scripts/versions.mjs", ...args], {
        cwd: dir,
        encoding: "utf8",
      }),
  };
}

test("sync separates shared code, server, web admin, site, desktop and Android versions", (t) => {
  const { read, run, json, save } = fixture(t);
  const oldLock = read("Cargo.lock");
  const publishedArch = read("packaging/arch/tonearm/PKGBUILD");
  const stale = run("--check");
  assert.equal(stale.status, 1);
  assert.match(stale.stderr, /version:sync/);
  assert.equal(read("Cargo.lock"), oldLock);
  const sync = run();
  assert.equal(sync.status, 0, sync.stderr);
  assert.equal(run("--check").status, 0);
  assert.equal(run().stdout, "");
  assert.equal(json("ui/packages/admin/package.json").version, versions.web);
  assert.equal(json("apps/site/package.json").version, versions.site);
  assert.equal(json("ui/packages/design/package.json").version, versions.design);
  assert.equal(json("apps/tonearm-app/package.json").version, versions.desktop);
  assert.equal(json(app + "/tauri.conf.json").version, versions.desktop);
  assert.equal(json(app + "/tauri.conf.json").identifier, "io.github.azazel55605.tonearm");
  const android = json(app + "/tauri.android.conf.json");
  assert.equal(android.identifier, "com.tonearm.player");
  assert.equal(android.version, versions.mobile);
  assert.equal(android.bundle.android.versionCode, versions.androidVersionCode);
  assert.equal(read("packaging/arch/tonearm/PKGBUILD"), publishedArch);
  assert.match(publishedArch, /^sha256sums=\('[0-9a-f]{64}'\)$/m);
  assert.match(read("packaging/arch/tonearm-git/PKGBUILD"), /^pkgver=3\.4\.5\.r0\.g0000000$/m);
  assert.match(read("Cargo.toml"), /^version = "6\.7\.8"$/m);
  assert.match(read(app + "/Cargo.toml"), /^version = "3\.4\.5"$/m);
  assert.match(read("crates/tonearm-server/Cargo.toml"), /^version = "1\.2\.3"$/m);
  assert.match(read("crates/tonearm-engine/Cargo.toml"), /^version = "7\.8\.9-rc\.1"$/m);
  const lock = read("Cargo.lock");
  assert.match(lock, /name = "tonearm-core"\r?\nversion = "6\.7\.8"/);
  assert.match(lock, /name = "tonearm-engine"\r?\nversion = "7\.8\.9-rc\.1"/);
  const dependencies = (text) =>
    text.replace(/(name = "tonearm-[^"]+"\r?\nversion = )"[^"]+"/g, "$1");
  assert.equal(dependencies(lock), dependencies(oldLock));
  save({ ...versions, crates: {} });
  assert.equal(run().status, 0);
  assert.match(read("crates/tonearm-engine/Cargo.toml"), /^version\.workspace = true$/m);
});

test("sync cannot silently fall back to the desktop ID for Android", (t) => {
  const { dir, read, run } = fixture(t);
  const before = read("Cargo.toml");
  writeFileSync(join(dir, app, "tauri.android.conf.json"), "{}");
  const sync = run();
  assert.equal(sync.status, 1);
  assert.match(sync.stderr, /Missing Android identifier/);
  assert.equal(read("Cargo.toml"), before);
});

test("bad versions never leave partial edits", (t) => {
  const { read, run, save } = fixture(t);
  const before = read("Cargo.toml");
  for (const patch of [
    { mobile: "1.2" },
    { web: "1.0.0-01" },
    { crates: { "tonearm-typo": "1.0.0" } },
    { androidVersionCode: 0 },
    { androidVersionCode: 2100000001 },
    { androidVersionCode: 5.2 },
  ]) {
    save({ ...versions, ...patch });
    assert.equal(run().status, 1);
    assert.equal(read("Cargo.toml"), before);
  }
});

test("Docker sync works with only Rust manifests and the lockfile", (t) => {
  const { run, read } = fixture(t, true);
  assert.equal(run("--rust-only").status, 0);
  assert.match(read("Cargo.lock"), /name = "tonearm-server"\r?\nversion = "1\.2\.3"/);
  assert.equal(run("--rust-only", "--check").status, 0);
});
