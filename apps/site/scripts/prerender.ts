// Writes the server-rendered page into the client build, so the HTML works without JavaScript.
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const root = join(import.meta.dirname, "..");
const page = join(root, "dist", "index.html");
const server = join(root, "dist-ssr", "entry-server.js");
const { render } = (await import(pathToFileURL(server).href)) as { render: () => string };
const template = readFileSync(page, "utf8");
if (!template.includes("<!--app-->")) throw new Error("dist/index.html has no <!--app--> marker");
writeFileSync(
  page,
  template.replace("<!--app-->", () => render()),
);
rmSync(join(root, "dist-ssr"), { recursive: true, force: true });
console.log("Pre-rendered dist/index.html");
