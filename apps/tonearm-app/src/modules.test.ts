// @vitest-environment node
import { readdirSync } from "node:fs";
import { expect, test } from "vitest";

test("extensionless imports are unambiguous on case-insensitive filesystems", () => {
  // Vite tries .ts before .tsx, so e.g. Scenes.tsx can resolve to scenes.ts on Windows.
  const modules = new Map<string, string>();
  const files = readdirSync(import.meta.dirname, { recursive: true, encoding: "utf8" });
  for (const file of files) {
    if (!/\.tsx?$/i.test(file) || /\.(d|test)\.tsx?$/i.test(file)) continue;
    const key = file.toLowerCase().replace(/\.tsx?$/, "");
    expect(modules.get(key), `Ambiguous module name for ${file}`).toBeUndefined();
    modules.set(key, file);
  }
});
