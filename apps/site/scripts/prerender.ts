// Writes each server-rendered page into a copy of the client build's index.html, so every page
// works without JavaScript. Cloudflare serves privacy.html at /privacy and 404.html for unknown paths.
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

interface PageMeta {
  path: string;
  file: string;
  title: string;
  description: string;
}

const root = join(import.meta.dirname, "..");
const dist = join(root, "dist");
const server = join(root, "dist-ssr", "entry-server.js");
const { render, pages } = (await import(pathToFileURL(server).href)) as {
  render: (url: string) => string;
  pages: PageMeta[];
};

const escape = (text: string) =>
  text.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");

const template = readFileSync(join(dist, "index.html"), "utf8");
const title = /<title>[^<]*<\/title>/;
const description = /(<meta\s+name="description"\s+content=")[^"]*(")/;
const ogTitle = /(<meta\s+property="og:title"\s+content=")[^"]*(")/;
const ogDescription = /(<meta\s+property="og:description"\s+content=")[^"]*(")/;
for (const [marker, found] of [
  ["<!--app-->", template.includes("<!--app-->")],
  ['meta property="og:title"', ogTitle.test(template)],
  ['meta property="og:description"', ogDescription.test(template)],
  ["<title>", title.test(template)],
  ['meta name="description"', description.test(template)],
] as const) {
  if (!found) throw new Error(`dist/index.html has no ${marker}`);
}

for (const page of pages) {
  const html = template
    .replace(title, () => `<title>${escape(page.title)}</title>`)
    .replace(description, (_, start: string, end: string) => start + escape(page.description) + end)
    .replace(ogTitle, (_, start: string, end: string) => start + escape(page.title) + end)
    .replace(
      ogDescription,
      (_, start: string, end: string) => start + escape(page.description) + end,
    )
    .replace("<!--app-->", () => render(page.path));
  writeFileSync(join(dist, page.file), html);
  console.log(`Pre-rendered dist/${page.file}`);
}
rmSync(join(root, "dist-ssr"), { recursive: true, force: true });
