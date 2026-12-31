import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Providers } from "./Providers";

// jsdom has no modal dialogs.
HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
};
HTMLDialogElement.prototype.close = function () {
  this.open = false;
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("Server providers", () => {
  it("links YouTube Music privately, reports a lower bitrate and keeps TIDAL login separate", async () => {
    let linked = false;
    let quality = "high";
    const calls: string[] = [];
    vi.stubGlobal("isSecureContext", true);
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init: RequestInit) => {
        calls.push(path);
        if (path.endsWith("/providers"))
          return Response.json([
            {
              provider: "ytmusic",
              configured: true,
              enabled: true,
              linked,
              quality,
              username: linked ? "Music fan" : null,
              access: linked ? "playback" : "login",
              collections: ["tracks", "liked", "albums", "artists", "playlists"],
            },
          ]);
        if (path.endsWith("/ytmusic/login")) {
          expect(init.method).toBe("POST");
          expect(JSON.parse(String(init.body))).toEqual({ cookie: "my-private-value" });
          linked = true;
        } else if (path.includes("/ytmusic/stream/")) {
          expect(new Headers(init.headers).get("Range")).toBe("bytes=0-4095");
          return new Response("0123ftypM4A test", {
            status: 206,
            headers: {
              "Content-Type": "audio/mp4",
              "X-Tonearm-Bitrate": "130",
              "X-Tonearm-Sample-Rate": "44100",
            },
          });
        } else if (path.endsWith("/ytmusic/account") && init.method === "PUT") {
          quality = JSON.parse(String(init.body)).quality;
        } else if (path.endsWith("/ytmusic/account") && init.method === "DELETE") {
          linked = false;
        } else if (path.includes("browse?kind=playlists")) {
          return Response.json({ items: [{ id: "p1", title: "Test mix", kind: "playlist" }] });
        }
        return new Response(null, { status: 204 });
      }),
    );
    render(<Providers userId={1} />);
    fireEvent.click(await screen.findByRole("button", { name: "Set up YouTube Music" }));
    const input = await screen.findByLabelText("YouTube Music session cookie");
    expect(input.getAttribute("type")).toBe("password");
    fireEvent.change(input, { target: { value: "my-private-value" } });
    fireEvent.click(screen.getByRole("button", { name: "Link YouTube Music" }));
    await screen.findByText("Music fan");
    expect(screen.queryByDisplayValue("my-private-value")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Test playback" }));
    await screen.findByText(/130 kbps · 44.1 kHz.*lower bitrate/);
    fireEvent.click(screen.getByLabelText("YouTube Music quality"));
    fireEvent.click(screen.getByRole("option", { name: /Normal/ }));
    await waitFor(() => expect(quality).toBe("normal"));
    fireEvent.click(screen.getByRole("button", { name: "Browse YouTube Music" }));
    fireEvent.click(await screen.findByRole("button", { name: "Playlists" }));
    await screen.findByText("Test mix");
    fireEvent.click(screen.getByRole("button", { name: "Settings for YouTube Music" }));
    fireEvent.click(screen.getByRole("button", { name: "Unlink account" }));
    await screen.findByRole("button", { name: "Link YouTube Music" });
    expect(calls.some((url) => url.includes("tidal") || url.includes("my-private-value"))).toBe(
      false,
    );
  });

  it("offers a server-side file import over insecure HTTP and shows a rejected session", async () => {
    vi.stubGlobal("isSecureContext", false);
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init: RequestInit) => {
        if (path.endsWith("/providers"))
          return Response.json([
            {
              provider: "ytmusic",
              configured: true,
              enabled: true,
              linked: false,
              access: "login",
              collections: [],
            },
          ]);
        expect(path).toBe("/api/v1/providers/ytmusic/login");
        expect(JSON.parse(String(init.body))).toEqual({ importAndRemove: true });
        return Response.json({ error: { message: "Session expired." } }, { status: 409 });
      }),
    );
    render(<Providers userId={42} />);
    fireEvent.click(await screen.findByRole("button", { name: "Set up YouTube Music" }));
    await screen.findByText("ytmusic-42.txt");
    expect(screen.queryByLabelText("YouTube Music session cookie")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Link and remove file" }));
    await screen.findByText("Session expired.");
  });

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
    // The Discogs card asks for its own status; nothing is browsed yet.
    expect(calls.filter((c) => c !== "/api/v1/integrations")).toEqual(["/api/v1/providers"]);
    fireEvent.click(enable);
    fireEvent.click(await screen.findByRole("button", { name: "Browse TuneIn Radio" }));
    fireEvent.change(screen.getByLabelText("Search TuneIn Radio"), { target: { value: "r&b" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    fireEvent.click(await screen.findByRole("button", { name: "Play Test FM" }));
    expect(calls.at(-1)).toBe("/api/v1/providers/tunein/search?q=r%26b");
    const audio = screen.getByLabelText("Test FM");
    expect(audio.getAttribute("src")).toBe("/api/v1/providers/tunein/stream/s42?prefer=mp3");
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(audio.hasAttribute("src")).toBe(false);
    expect(pause).toHaveBeenCalled();
    expect(load).toHaveBeenCalled();
  });

  it("resumes a pending device approval and cancels just that login", async () => {
    let pending = true;
    const calls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init: RequestInit) => {
        calls.push(`${init.method} ${path}`);
        if (path.endsWith("/providers"))
          return Response.json([
            {
              provider: "tidal",
              enabled: true,
              configured: true,
              access: "login",
              linked: false,
              collections: [],
            },
          ]);
        if (path.endsWith("/login/session")) {
          pending = false;
          return new Response(null, { status: 204 });
        }
        return Response.json({
          linked: false,
          pending: pending
            ? {
                loginId: "session",
                userCode: "ABC123",
                verificationUri: "https://link.tidal.com",
                verificationUriComplete: "https://link.tidal.com/ABC123",
                interval: 30,
              }
            : null,
        });
      }),
    );
    render(<Providers />);
    await screen.findByText("Waiting for approval");
    fireEvent.click(await screen.findByRole("button", { name: "Set up TIDAL" }));
    const open = await screen.findByRole("link", { name: "Open TIDAL to approve" });
    expect(open.getAttribute("href")).toBe("https://link.tidal.com/ABC123");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await screen.findByRole("button", { name: "Link TIDAL" });
    expect(calls).toContain("DELETE /api/v1/providers/tidal/login/session");
    expect(calls.some((c) => c.endsWith("/account"))).toBe(false);
  });

  it("stops polling without deleting account settings on servers without a login ID", async () => {
    const calls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init: RequestInit) => {
        calls.push(`${init.method} ${path}`);
        if (path.endsWith("/providers"))
          return Response.json([
            {
              provider: "tidal",
              enabled: true,
              configured: true,
              access: "login",
              linked: false,
              collections: [],
            },
          ]);
        if (init.method === "GET") return new Response(null, { status: 405 });
        return Response.json({
          userCode: "ABC123",
          verificationUri: "https://link.tidal.com",
          interval: 30,
        });
      }),
    );
    render(<Providers />);
    fireEvent.click(await screen.findByRole("button", { name: "Set up TIDAL" }));
    fireEvent.click(await screen.findByRole("button", { name: "Link TIDAL" }));
    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    await screen.findByRole("button", { name: "Link TIDAL" });
    expect(calls.some((c) => c.startsWith("DELETE "))).toBe(false);
  });

  it("separates catalogue browsing from device approval and private collections", async () => {
    let linked = false;
    const calls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init: RequestInit) => {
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
        if (path.endsWith("/login") && init.method === "GET")
          return Response.json({ linked: false, pending: null });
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
    fireEvent.click(await screen.findByRole("button", { name: "Browse TIDAL" }));
    fireEvent.change(screen.getByLabelText("Search TIDAL"), { target: { value: "test" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    await screen.findByText("Test song");
    expect(screen.queryByRole("button", { name: "Play Test song" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Set up TIDAL" }));
    fireEvent.click(screen.getByRole("button", { name: "Link TIDAL" }));
    expect(await screen.findByText("ABC123")).toBeTruthy();
    // Linking goes on while the source is browsed.
    fireEvent.click(screen.getByRole("button", { name: "Browse TIDAL" }));
    fireEvent.click(await screen.findByRole("button", { name: "Tracks" }));
    await waitFor(() => expect(calls).toContain("/api/v1/providers/tidal/browse?kind=tracks"));
    expect(await screen.findByRole("button", { name: "Play Test song" })).toBeTruthy();
  });

  it("counts down the code and offers a new one once it expires", async () => {
    let expiresAt = Date.now() / 1000 + 65;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init: RequestInit) => {
        if (path.endsWith("/providers"))
          return Response.json([
            {
              provider: "tidal",
              enabled: true,
              configured: true,
              access: "login",
              linked: false,
              collections: [],
            },
          ]);
        const login = {
          loginId: "session",
          userCode: "ABC123",
          verificationUri: "https://link.tidal.com",
          verificationUriComplete: null,
          expiresAt,
          interval: 600,
        };
        if (init.method === "GET") return Response.json({ linked: false, pending: login });
        return Response.json(login);
      }),
    );
    render(<Providers />);
    fireEvent.click(await screen.findByRole("button", { name: "Set up TIDAL" }));
    expect(await screen.findByText("Expires in 1:05")).toBeTruthy();
    // Without a complete link, the code is typed in at TIDAL's page.
    expect(screen.getByRole("link", { name: "Open link.tidal.com" }).getAttribute("href")).toBe(
      "https://link.tidal.com",
    );
    cleanup();
    expiresAt = Date.now() / 1000 - 1;
    render(<Providers />);
    fireEvent.click(await screen.findByRole("button", { name: "Set up TIDAL" }));
    const restart = await screen.findByRole("button", { name: "Get a new code" });
    expiresAt = Date.now() / 1000 + 300;
    fireEvent.click(restart);
    expect(await screen.findByText("Expires in 5:00")).toBeTruthy();
  });

  it("tests public sources without account forms and picks an Internet Archive format", async () => {
    const calls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string) => {
        calls.push(path);
        if (path.endsWith("/providers"))
          return Response.json(
            ["orf", "archive", "ambient"].map((provider) => ({
              provider,
              configured: true,
              enabled: true,
              linked: false,
              quality: null,
              username: null,
              access: "playback",
              collections:
                provider === "orf" ? ["stations"] : provider === "archive" ? ["audio"] : ["sounds"],
            })),
          );
        if (path.includes("/orf/browse?kind=stations"))
          return Response.json({
            items: [
              {
                provider: "orf",
                kind: "station",
                id: "fm4",
                title: "FM4",
                live: true,
                stream: "/api/v1/providers/orf/stream/fm4",
              },
            ],
            next: null,
          });
        if (path.includes("/archive/browse?kind=audio"))
          return Response.json({
            items: [
              {
                provider: "archive",
                kind: "album",
                id: "gd1977.sbd",
                title: "Live 1977",
                live: false,
                stream: null,
                source: {
                  url: "https://archive.org/details/gd1977.sbd",
                  rights: null,
                  license: null,
                },
              },
            ],
            next: null,
          });
        if (path.includes("/archive/browse?kind=album"))
          return Response.json({
            items: [
              {
                provider: "archive",
                kind: "track",
                id: "t1",
                title: path.includes("format=mp3") ? "Scarlet (MP3)" : "Scarlet",
                live: false,
                stream: "/api/v1/providers/archive/stream/t1",
                formats: ["flac", "mp3"],
              },
            ],
            next: null,
          });
        return new Response(null, { status: 204 });
      }),
    );
    vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => undefined);
    vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => undefined);
    render(<Providers />);
    expect((await screen.findAllByText("Public access")).length).toBe(2);
    expect(screen.getByText("Generated audio")).toBeTruthy();
    expect(screen.queryByLabelText(/username|cookie/i)).toBeNull();
    const [orfTest] = screen.getAllByRole("button", { name: "Test playback" });
    fireEvent.click(orfTest as HTMLElement);
    expect(await screen.findByLabelText("FM4")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Browse Internet Archive" }));
    fireEvent.click(await screen.findByRole("button", { name: "Audio" }));
    fireEvent.click(await screen.findByRole("button", { name: "Open Live 1977" }));
    await screen.findByText("Scarlet");
    expect(screen.getByRole("link", { name: "View on Internet Archive" })).toBeTruthy();
    fireEvent.click(screen.getByRole("combobox", { name: "Preferred format" }));
    fireEvent.click(screen.getByRole("option", { name: "MP3", hidden: true }));
    await screen.findByText("Scarlet (MP3)");
    expect(calls.some((c) => c.includes("kind=album&id=gd1977.sbd&format=mp3"))).toBe(true);
    // Back still returns to the search results, not the FLAC page.
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    await screen.findByText("Live 1977");
  });
});
