import { repo, repository } from "./links.ts";

export interface Release {
  tag: string;
  files: string[];
  arch?: boolean;
}

const stableTag = /^v\d+\.\d+\.\d+$/;
const userAgent = "Tonearm-website";

function isInstaller(name: unknown): name is string {
  return (
    typeof name === "string" &&
    /^tonearm[-_][a-z0-9._+-]+\.(?:deb|rpm|tar\.xz|exe|msi|apk)$/i.test(name) &&
    !/[-_]debug[.-]/i.test(name)
  );
}

function publicAssets(tag: string, names: unknown[]): Release {
  const release: Release = { tag, files: names.filter(isInstaller) };
  if (names.includes("PKGBUILD")) release.arch = true;
  return release;
}

// Keep GitHub requests on the server. Only public, uploaded installer names
// cross the boundary. The browser builds links under the known repository.
async function fromApi(): Promise<Release | null> {
  const response = await fetch(`https://api.github.com/repos/${repository}/releases/latest`, {
    headers: { Accept: "application/vnd.github+json", "User-Agent": userAgent },
    signal: AbortSignal.timeout(5000),
  });
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`GitHub API returned ${response.status}`);
  const value: unknown = await response.json();
  if (!value || typeof value !== "object") throw new Error("Missing GitHub release");
  const { tag_name: tag, assets, draft, prerelease } = value as Record<string, unknown>;
  if (
    typeof tag !== "string" ||
    !stableTag.test(tag) ||
    draft ||
    prerelease ||
    !Array.isArray(assets)
  ) {
    throw new Error("Expected a stable version tag and assets");
  }
  return publicAssets(
    tag,
    assets.filter((a) => a?.state === "uploaded").map((a) => a.name),
  );
}

// Shared build and Worker IPs can lose access to the unauthenticated REST API.
// GitHub's release page loads its public downloads in a separate HTML fragment.
async function fromReleasePage(): Promise<Release> {
  const options: RequestInit = {
    headers: { Accept: "text/html", "User-Agent": userAgent },
    signal: AbortSignal.timeout(5000),
    redirect: "manual",
  };
  const latest = await fetch(`${repo}/releases/latest`, options);
  const location = latest.headers.get("Location");
  const prefix = `${repo}/releases/tag/`;
  if (latest.status !== 302 || !location?.startsWith(prefix)) {
    throw new Error("Missing GitHub release redirect");
  }
  const tag = location.slice(prefix.length);
  if (!stableTag.test(tag)) throw new Error("Expected a stable version tag");

  const assets = await fetch(`${repo}/releases/expanded_assets/${tag}`, options);
  if (!assets.ok) throw new Error("Missing public release assets");
  const path = `/${repository}/releases/download/${tag}/`;
  const files = new Set<string>();
  for (const [, href] of (await assets.text()).matchAll(/\shref="([^"]+)"/g)) {
    if (!href?.startsWith(path)) continue;
    const name = href.slice(path.length);
    files.add(name);
  }
  const release = publicAssets(tag, [...files]);
  if (!release.files.length) throw new Error("No installer links found");
  return release;
}

export async function latestRelease(): Promise<Response> {
  try {
    const release = await fromApi().catch(fromReleasePage);
    const ttl = release?.files.length ? 600 : 60;
    return Response.json(release, { headers: { "Cache-Control": `public, max-age=${ttl}` } });
  } catch {
    return Response.json(null, { status: 503, headers: { "Cache-Control": "no-store" } });
  }
}
