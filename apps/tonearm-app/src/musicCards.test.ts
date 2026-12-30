import { describe, expect, it, vi } from "vitest";
import { musicCards, androidMusicCards, musicCardId } from "./musicCards";
import { invoke } from "@tauri-apps/api/core";
import { server } from "./bridge";
const fakes = vi.hoisted(() => ({ stop: vi.fn(), listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: fakes.listen }));
vi.mock("./bridge", () => ({ server: { get: vi.fn(), send: vi.fn() } }));
const id = "0123456789abcdef".repeat(2);
const uri = "tonearm://card/" + id;
describe("music cards", () => {
  it("only accepts opaque references and never opens a URL from a scan", () => {
    expect(musicCardId(uri)).toBe(id);
    expect(musicCardId(id)).toBe(id);
    for (const input of [
      "https://example.org/" + id,
      uri + "?play=true",
      uri + "/play",
      "../connect",
      "tonearm://card/",
    ]) {
      expect(musicCardId(input)).toBeNull();
      expect(() => musicCards.preview(input)).toThrow();
    }
    expect(server.get).not.toHaveBeenCalled();
  });
  it("previews before asking to play the same revision", () => {
    musicCards.preview(uri);
    expect(server.get).toHaveBeenCalledWith("jukebox/cards/" + id);
    expect(server.send).not.toHaveBeenCalled();
    const output = { type: "cast", device: 42 } as const;
    musicCards.play({ id, revision: 7 }, output, true);
    expect(server.send).toHaveBeenCalledWith("POST", "jukebox/cards/" + id + "/play", {
      revision: 7,
      output,
      pauseHistory: true,
    });
  });
  it("drains the pending launch without playing it or writing a tag", async () => {
    fakes.listen.mockResolvedValue(fakes.stop);
    vi.mocked(invoke).mockResolvedValueOnce({ type: "preview", id }).mockResolvedValueOnce({});
    const receive = vi.fn();
    const stop = await androidMusicCards.subscribe(receive, vi.fn());
    await vi.waitFor(() => expect(receive).toHaveBeenCalledWith({ type: "preview", id }));
    expect(invoke).toHaveBeenCalledWith("android_music_card", { request: { type: "take" } });
    stop();
    expect(fakes.stop).toHaveBeenCalled();
    await androidMusicCards.write(uri);
    expect(invoke).toHaveBeenLastCalledWith("android_music_card", {
      request: { type: "write", id, replace: false },
    });
  });
});
