import { describe, expect, it, vi } from "vitest";
import { chunk, Clock, pair } from "./playback";

describe("kiosk clock", () => {
  it("uses the shortest round trip and ages out stale estimates", () => {
    const clock = new Clock();
    function probe(offset: number, out: number, back: number) {
      clock.sample(
        {
          client_transmitted: 100,
          server_received: 100 + offset + out,
          server_transmitted: 110 + offset + out,
        },
        110 + out + back,
      );
    }
    probe(93_000, 20, 20);
    probe(93_000, 100, 900);
    expect(clock.offset).toBe(93_000);
    for (let i = 0; i < 10; i++) probe(93_050, 55, 55);
    expect(clock.offset).toBe(93_050);
    probe(0, 600_000, 1);
    expect(clock.offset).toBe(93_050);
  });
  it("reads network order microseconds without truncating to 32 bits", () => {
    const bytes = new ArrayBuffer(13 + 4 * 960);
    const view = new DataView(bytes);
    view.setUint8(0, 4);
    view.setBigInt64(1, 10_000_000_000n);
    expect(chunk(bytes)).toMatchObject({ stamp: 10_000_000_000, frames: 960 });
    expect(chunk(bytes.slice(0, -1))).toBeNull();
    view.setUint8(0, 8);
    expect(chunk(bytes)).toBeNull();
  });
  it("never sends admin credentials or puts the code in the URL", async () => {
    const fetch = vi
      .fn()
      .mockResolvedValue({ ok: true, json: async () => ({ token: "scoped", id: "one" }) });
    vi.stubGlobal("fetch", fetch);
    try {
      expect(await pair("ABC", "Study")).toEqual({ name: "Study", token: "scoped" });
      expect(fetch).toHaveBeenCalledWith(
        "/api/v1/sendspin/pair",
        expect.objectContaining({
          method: "POST",
          credentials: "omit",
          body: JSON.stringify({ code: "ABC", name: "Study" }),
        }),
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
