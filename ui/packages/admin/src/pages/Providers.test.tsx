import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Providers } from "./Providers";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("Server providers", () => {
  it("enables radio, escapes searches and stops the server relay on close", async () => {
    let enabled = false;
    const calls: string[] = [];
    const pause = vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
    const load = vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
    vi.spyOn(HTMLMediaElement.prototype, "canPlayType").mockReturnValue("");
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init: RequestInit) => {
        calls.push(path);
        if (path.endsWith("/providers"))
          return Response.json([
            {
              provider: "tunein",
              access: enabled ? "playback" : "off",
              enabled,
              configured: true,
              collections: ["music"],
            },
            {
              provider: "tidal",
              access: "off",
              enabled: false,
              configured: false,
              collections: [],
            },
          ]);
        if (init.method === "PUT") {
          enabled = JSON.parse(String(init.body)).enabled;
          return new Response(null, { status: 204 });
        }
        return Response.json({
          items: [
            {
              kind: "station",
              title: "Test FM",
              id: "s42",
              live: true,
              stream: "/api/v1/providers/tunein/stream/s42",
            },
          ],
          next: null,
        });
      }),
    );
    render(<Providers />);
    const enable = await screen.findByRole("button", { name: "Enable TuneIn Radio" });
    expect(screen.queryByRole("button", { name: "Enable TIDAL" })).toBeNull();
    expect(calls).toEqual(["/api/v1/providers"]);
    fireEvent.click(enable);
    fireEvent.click(await screen.findByRole("button", { name: "Browse" }));
    fireEvent.change(screen.getByLabelText("Search TuneIn Radio"), { target: { value: "r&b" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    fireEvent.click(await screen.findByRole("button", { name: "Play Test FM" }));
    expect(calls.at(-1)).toBe("/api/v1/providers/tunein/search?q=r%26b");
    const audio = screen.getByLabelText("Test FM");
    expect(audio.getAttribute("src")).toBe("/api/v1/providers/tunein/stream/s42?prefer=mp3");
    fireEvent.click(screen.getByRole("button", { name: "Close browser" }));
    expect(audio.hasAttribute("src")).toBe(false);
    expect(pause).toHaveBeenCalled();
    expect(load).toHaveBeenCalled();
  });

  it("separates catalogue browsing from device approval and private collections", async () => {
    let linked = false;
    const calls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string) => {
        calls.push(path);
        if (path.endsWith("/providers"))
          return Response.json([
            {
              provider: "tidal",
              configured: true,
              enabled: true,
              linked,
              access: linked ? "playback" : "catalog",
              collections: linked ? ["tracks", "albums"] : [],
              quality: "lossless",
            },
          ]);
        if (path.endsWith("/login"))
          return Response.json({
            userCode: "ABC123",
            verificationUri: "https://link.tidal.com",
            interval: 0.1,
          });
        if (path.endsWith("/poll")) {
          linked = true;
          return Response.json({ linked: true, retryAfter: 0 });
        }
        return Response.json({
          items: [
            {
              kind: "track",
              title: "Test song",
              id: "42",
              stream: linked ? "/api/v1/providers/tidal/stream/42" : null,
            },
          ],
          next: null,
        });
      }),
    );
    render(<Providers />);
    fireEvent.click(await screen.findByRole("button", { name: "Browse" }));
    fireEvent.change(screen.getByLabelText("Search TIDAL"), { target: { value: "test" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    await screen.findByText("Test song");
    expect(screen.queryByRole("button", { name: "Play Test song" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Link TIDAL" }));
    expect(await screen.findByText("ABC123")).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Tracks" }));
    await waitFor(() => expect(calls).toContain("/api/v1/providers/tidal/browse?kind=tracks"));
    expect(await screen.findByRole("button", { name: "Play Test song" })).toBeTruthy();
  });
});
