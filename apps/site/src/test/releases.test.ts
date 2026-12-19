// @vitest-environment node
import { afterEach, expect, it, vi } from "vitest";
import { latestRelease } from "../releases";
import worker from "../worker";

afterEach(() => vi.unstubAllGlobals());

const release = {
  tag_name: "v0.1.0",
  draft: false,
  prerelease: false,
  assets: [
    {
      name: "Tonearm_0.1.0_amd64.deb",
      state: "uploaded",
      browser_download_url: "https://other.invalid/file",
    },
    { name: "tonearm-0.1.0-x86_64-linux.tar.xz", state: "uploaded" },
    { name: "Tonearm-0.1.0-1.x86_64.rpm", state: "uploaded" },
    { name: "Tonearm_0.1.0_x64_en-US.msi", state: "uploaded" },
    { name: "Tonearm_0.1.0_x64-setup.exe", state: "uploaded" },
  ],
};

it("returns only finished installers from the public release and caches a single result", async () => {
  const github = vi.fn().mockResolvedValue(
    Response.json({
      ...release,
      assets: [
        ...release.assets,
        { name: "Tonearm-latest.exe", state: "starter" },
        { name: "tonearm-0.1.0.aab", state: "uploaded" },
        { name: "tonearm-debug.apk", state: "uploaded" },
        { name: "tonearm-../../unsafe.exe", state: "uploaded" },
        { name: "other.exe", state: "uploaded" },
      ],
    }),
  );
  vi.stubGlobal("fetch", github);
  const responses = new Map<string, Response>();
  const cache = {
    match: (key: string) => responses.get(key),
    put: (key: string, value: Response) => responses.set(key, value),
  };
  vi.stubGlobal("caches", { open: async () => cache });
  const env = { ASSETS: { fetch: vi.fn() } };
  const url = "https://example.org/api/releases/latest";
  const first = await worker.fetch(
    new Request(url + "?query", { headers: { Cookie: "private" } }),
    env,
  );
  expect(first.headers.get("Cache-Control")).toBe("public, max-age=600");
  const expected = { tag: release.tag_name, files: release.assets.map((a) => a.name) };
  expect(await first.json()).toEqual(expected);
  expect(await (await worker.fetch(new Request(url), env)).json()).toEqual(expected);
  expect(github).toHaveBeenCalledTimes(1);
  expect(github).toHaveBeenCalledWith(
    "https://api.github.com/repos/Azazel55605/tonearm/releases/latest",
    expect.objectContaining({
      headers: { Accept: "application/vnd.github+json", "User-Agent": "Tonearm-website" },
    }),
  );
  expect(env.ASSETS.fetch).not.toHaveBeenCalled();
});

it("refreshes soon before the first release and while installers are missing", async () => {
  vi.stubGlobal(
    "fetch",
    vi
      .fn()
      .mockResolvedValueOnce(new Response(null, { status: 404 }))
      .mockResolvedValueOnce(Response.json({ ...release, assets: [] })),
  );
  for (const data of [null, { tag: release.tag_name, files: [] }]) {
    const response = await latestRelease();
    expect(response.status).toBe(200);
    expect(response.headers.get("Cache-Control")).toBe("public, max-age=60");
    expect(await response.json()).toEqual(data);
  }
});

it("never caches a failed check or an invalid release", async () => {
  vi.stubGlobal(
    "fetch",
    vi
      .fn()
      .mockRejectedValueOnce(new Error("network"))
      .mockResolvedValueOnce(new Response(null, { status: 403 }))
      .mockResolvedValueOnce(Response.json({ ...release, prerelease: true }))
      .mockResolvedValueOnce(Response.json({ ...release, draft: true }))
      .mockResolvedValueOnce(Response.json({ ...release, tag_name: "../main" })),
  );
  for (let i = 0; i < 5; i++) {
    const response = await latestRelease();
    expect(response.status).toBe(503);
    expect(response.headers.get("Cache-Control")).toBe("no-store");
    expect(await response.json()).toBeNull();
  }
});

it("keeps static pages on the assets binding and rejects writes to the download list", async () => {
  const env = { ASSETS: { fetch: vi.fn().mockResolvedValue(new Response("privacy")) } };
  const page = await worker.fetch(new Request("https://example.org/privacy"), env);
  expect(await page.text()).toBe("privacy");
  const post = new Request("https://example.org/api/releases/latest", { method: "POST" });
  expect((await worker.fetch(post, env)).status).toBe(405);
  expect(env.ASSETS.fetch).toHaveBeenCalledOnce();
});
