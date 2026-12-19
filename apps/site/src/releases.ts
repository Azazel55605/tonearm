import { repository } from "./links.ts";

export interface Release {
  tag: string;
  files: string[];
}

// Keep GitHub requests on the server. Only public, uploaded installer names
// cross the boundary. The browser builds links under the known repository.
function installers(value: unknown): Release {
  if (!value || typeof value !== "object") throw new Error("Missing GitHub release");
  const { tag_name: tag, assets, draft, prerelease } = value as Record<string, unknown>;
  if (
    typeof tag !== "string" ||
    !/^v\d+\.\d+\.\d+$/.test(tag) ||
    draft ||
    prerelease ||
    !Array.isArray(assets)
  ) {
    throw new Error("Expected a stable version tag and assets");
  }
  const files: string[] = [];
  for (const asset of assets) {
    const name = asset?.name;
    if (
      asset?.state === "uploaded" &&
      typeof name === "string" &&
      /^tonearm[-_][a-z0-9._+-]+\.(?:deb|rpm|tar\.xz|exe|msi|apk)$/i.test(name) &&
      !/[-_]debug[.-]/i.test(name)
    ) {
      files.push(name);
    }
  }
  return { tag, files };
}

export async function latestRelease(): Promise<Response> {
  try {
    const response = await fetch(`https://api.github.com/repos/${repository}/releases/latest`, {
      headers: { Accept: "application/vnd.github+json", "User-Agent": "Tonearm-website" },
      signal: AbortSignal.timeout(5000),
    });
    // Until the first release, GitHub returns 404. Also refresh quickly if
    // a release has just been created and its packages are still uploading.
    if (!response.ok && response.status !== 404) throw new Error("GitHub unavailable");
    const release = response.ok ? installers(await response.json()) : null;
    const ttl = release?.files.length ? 600 : 60;
    return Response.json(release, { headers: { "Cache-Control": `public, max-age=${ttl}` } });
  } catch {
    return Response.json(null, { status: 503, headers: { "Cache-Control": "no-store" } });
  }
}
