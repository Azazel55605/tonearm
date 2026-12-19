import { releasePath } from "./links";
import { latestRelease } from "./releases";

interface Env {
  ASSETS: { fetch(request: Request): Promise<Response> };
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname !== releasePath) return env.ASSETS.fetch(request);
    if (request.method !== "GET")
      return new Response(null, { status: 405, headers: { Allow: "GET" } });

    // Cache one public result per edge location, regardless of visitor,
    // cookies or query parameters. Never pass the incoming request to GitHub.
    const cache = await caches.open("tonearm-releases");
    const key = url.origin + releasePath;
    const cached = await cache.match(key);
    if (cached) return cached;

    const response = await latestRelease();
    if (response.ok) await cache.put(key, response.clone());
    return response;
  },
};
