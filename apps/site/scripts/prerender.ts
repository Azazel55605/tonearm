// Writes each server-rendered page into a copy of the client build's index.html, so every page
// works without JavaScript. Cloudflare serves privacy.html at /privacy and 404.html for unknown paths.
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { latestRelease, type Release } from "../src/releases.ts";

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
  render: (url: string, release: Release | null) => string;
  pages: PageMeta[];
};

const escape = (text: string) =>
  text.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");

// Use the same validated snapshot for static HTML and hydration. A build
// without access to GitHub still produces the source and GitHub links.
const release: Release | null = await (await latestRelease()).json();
if (release?.files.length) {
  console.log(`Including ${release.tag} with ${release.files.length} installers`);
} else {
  console.warn("No installers available at build time. The site will check again at runtime.");
}
const template = readFileSync(join(dist, "index.html"), "utf8").replace(
  '<div id="root">',
  () => `<div id="root" data-release="${escape(JSON.stringify(release))}">`,
);
const title = /<title>[^<]*<\/title>/;
const description = /(<meta\s+name="description"\s+content=")[^"]*(")/;
const ogTitle = /(<meta\s+property="og:title"\s+content=")[^"]*(")/;
const ogDescription = /(<meta\s+property="og:description"\s+content=")[^"]*(")/;
for (const [marker, found] of [
  ["release snapshot", template.includes('id="root" data-release="')],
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
    .replace("<!--app-->", () => render(page.path, release));
  writeFileSync(join(dist, page.file), html);
  console.log(`Pre-rendered dist/${page.file}`);
}
rmSync(join(root, "dist-ssr"), { recursive: true, force: true });
