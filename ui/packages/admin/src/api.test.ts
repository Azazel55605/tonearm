import { describe, expect, it, vi } from "vitest";
import { ApiError, createApi, formatBytes, formatHours } from "./api";

function server(status: number, body?: unknown) {
  return vi.fn(
    async () =>
      new Response(body === undefined ? null : JSON.stringify(body), {
        status,
        headers: { "content-type": "application/json" },
      }),
  );
}

describe("api client", () => {
  it("keeps feed secrets in POST bodies and maps Discogs matches to editions", async () => {
    const f = server(200, {});
    const actions = createApi(f).integrations;
    const url = "https://example.org/rss?key=private-link";
    await actions.podcastAdd(url);
    await actions.podcastReplace("show-id", url);
    await actions.discogsMatch(12, 42);
    await actions.discogsMatch(12, null);
    const calls = f.mock.calls as unknown as [string, RequestInit][];
    expect(
      calls.map(([path, init]) => {
        expect(path).toBe("/api/v1/integrations");
        expect(init.method).toBe("POST");
        return JSON.parse(String(init.body)) as unknown;
      }),
    ).toEqual([
      { type: "podcastAdd", url },
      { type: "podcastReplace", id: "show-id", url },
      { type: "discogsMatch", albumId: 12, releaseId: 42 },
      { type: "discogsMatch", albumId: 12, releaseId: null },
    ]);
  });

  it("sends JSON to /api/v1 with the session cookie", async () => {
    const f = server(200, { token: "tas_x", user: { id: 1, username: "a", role: "admin" } });
    await createApi(f).login("a", "secret password");
    const [url, init] = f.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("/api/v1/auth/login");
    expect(init.method).toBe("POST");
    expect(init.credentials).toBe("same-origin");
    expect(JSON.parse(String(init.body))).toEqual({ username: "a", password: "secret password" });
  });

  it("turns error bodies into ApiError with the server's message", async () => {
    const f = server(409, {
      error: { code: "conflict", message: "That folder is already in the library." },
    });
    const err = await createApi(f)
      .addRoot("/music")
      .catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect(err).toMatchObject({
      status: 409,
      code: "conflict",
      message: "That folder is already in the library.",
    });
  });

  it("explains errors without a body", async () => {
    const err = await createApi(server(502))
      .stats()
      .catch((e: unknown) => e);
    expect(err).toMatchObject({ status: 502, message: expect.stringContaining("502") });
  });

  it("explains an unreachable server", async () => {
    const f = vi.fn(async () => {
      throw new TypeError("fetch failed");
    });
    const err = await createApi(f)
      .me()
      .catch((e: unknown) => e);
    expect(err).toMatchObject({ status: 0, code: "network" });
  });

  it("accepts empty success responses", async () => {
    await expect(createApi(server(204)).deleteUser(3)).resolves.toBeUndefined();
    await expect(createApi(server(202)).cancelScan()).resolves.toBeNull();
  });
});

describe("formatting", () => {
  it("formats sizes and durations", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1_500_000)).toBe("1.5 MB");
    expect(formatBytes(734_000_000_000)).toBe("734 GB");
    expect(formatHours(27_000)).toBe("under a minute");
    expect(formatHours(30 * 60_000)).toBe("30 min");
    expect(formatHours(5.5 * 3_600_000)).toBe("5.5 h");
    expect(formatHours(120 * 3_600_000)).toBe("120 h");
  });
});

it("reads local candidates and sends the selected artist ID to Tonearm", async () => {
  const send = server(200, {});
  const api = createApi(send);
  await api.people({ q: "A & B", review: true });
  await api.personMatch("person");
  await api.setPersonMatch("person", { action: "select", artistId: "artist" });
  expect(send).toHaveBeenCalledWith(
    "/api/v1/library/people?q=A+%26+B&review=true&offset=0&limit=100",
    expect.objectContaining({ method: "GET" }),
  );
  expect(send).toHaveBeenCalledWith(
    "/api/v1/people/person/match",
    expect.objectContaining({ method: "GET" }),
  );
  expect(send).toHaveBeenCalledWith(
    "/api/v1/people/person/match",
    expect.objectContaining({
      method: "PUT",
      body: JSON.stringify({ action: "select", artistId: "artist" }),
    }),
  );
});
