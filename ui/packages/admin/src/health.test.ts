import { describe, expect, it } from "vitest";
import { fetchHealth } from "./health";

const respond = (status: number, body: unknown) =>
  (async () => new Response(JSON.stringify(body), { status })) as unknown as typeof fetch;

describe("fetchHealth", () => {
  it("reads a healthy response", async () => {
    expect(await fetchHealth(respond(200, { status: "ok", version: "0.1.0" }))).toEqual({
      kind: "ok",
      health: { status: "ok", version: "0.1.0" },
    });
  });

  it("explains an error status", async () => {
    const r = await fetchHealth(respond(503, {}));
    expect(r).toMatchObject({ kind: "error", message: expect.stringContaining("503") });
  });

  it("explains an unreachable server", async () => {
    const failing = (async () => {
      throw new TypeError("network");
    }) as unknown as typeof fetch;
    expect(await fetchHealth(failing)).toMatchObject({ kind: "error" });
  });
});
