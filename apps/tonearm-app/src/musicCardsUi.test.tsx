import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { CardOutput, CardPreview, CardResult, MusicCard, PrintJob } from "./musicCards";
import type { Track } from "./bridge";
import type { Scene, SceneLibrary } from "./scenes";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => undefined)) }));

const { CardScanButton, MusicCardsHost, CardsScreen } = await import("./CardsUi");
const { CardPrintScreen } = await import("./PrintCards");
const { CardReadersSection, readerCommands } = await import("./CardReaders");
const { CardLink, cardLink } = await import("./cardLink");
const { androidMusicCards } = await import("./musicCards");
const { finishCard, loadTracks } = await import("./cardPlay");
const { cardsOf, cardFrame } = await import("./cardPrint");
const { menuActions } = await import("./ItemMenu");
const { serverSource } = await import("./sources");
const { scenes } = await import("./scenes");

beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
});

const id = (c: string) => c.repeat(32);
const card = (c: string, patch: Partial<MusicCard> = {}): MusicCard => ({
  id: id(c),
  revision: 1,
  uri: `tonearm://card/${id(c)}`,
  label: `Card ${c}`,
  shared: false,
  mine: true,
  updatedAt: 1,
  selection: { type: "album", id: 7 },
  ...patch,
});
const preview = (of: MusicCard, patch: Partial<CardPreview> = {}): CardPreview => ({
  ...of,
  info: { kind: "album", title: "Night Drive", subtitle: "The Examples", artworkId: null },
  ...patch,
});
const room = (patch: Partial<CardOutput> = {}): CardOutput => ({
  name: "Kitchen",
  output: { type: "cast", device: 4 },
  mine: true,
  here: false,
  kind: "cast",
  available: true,
  status: "available",
  volume: true,
  scenes: [],
  ...patch,
});
const sheet = {
  html: "<p>one</p>",
  widthMm: 85.6,
  heightMm: 54,
  pageWidthMm: 210,
  pageHeightMm: 297,
  pages: 1,
  perPage: 8,
};

type Reply = unknown;
type Handler = (body: never, path: string) => Reply;
/** Answers `METHOD path`; an Error is thrown as the server's message. */
let routes: Record<string, Handler>;
const sent = (method: string, path: string) =>
  vi
    .mocked(invoke)
    .mock.calls.map(([name, args]) => ({ name, args: args as Record<string, unknown> }))
    .filter((c) => c.name === "api_send" && c.args["method"] === method && c.args["path"] === path)
    .map((c) => c.args["body"]);

beforeEach(() => {
  routes = { "GET jukebox/cards": () => [], "GET jukebox/outputs": () => [] };
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation((name: string, raw?: unknown) => {
    const args = (raw ?? {}) as { method?: string; path?: string; body?: never };
    const key =
      name === "api_get" || name === "api_send"
        ? `${name === "api_get" ? "GET" : args.method} ${args.path}`
        : name;
    const handler = routes[key];
    if (!handler) return Promise.resolve(null);
    const reply = handler((args.body ?? raw) as never, key);
    return reply instanceof Error ? Promise.reject(reply.message) : Promise.resolve(reply);
  });
});
afterEach(() => {
  cleanup();
  cardLink.take();
  cardLink.cancel();
});

function host(children: ReactNode, props: Partial<Parameters<typeof MusicCardsHost>[0]> = {}) {
  const onPlay = vi.fn(async () => undefined);
  const view = (more: typeof props = {}) => (
    <MusicCardsHost
      signedIn
      offline={false}
      android={false}
      narrow={false}
      onPlay={onPlay}
      onPrint={() => undefined}
      onConnect={() => undefined}
      onOpenChange={() => undefined}
      {...props}
      {...more}
    >
      {children}
    </MusicCardsHost>
  );
  const r = render(view());
  return { onPlay, update: (more: typeof props) => r.rerender(view(more)) };
}
const list = <CardsScreen android={false} narrow={false} onPrint={() => undefined} />;
const scan = (c: string) => act(() => cardLink.receive({ type: "preview", id: id(c) }));

describe("the card list", () => {
  it("keeps the actions of a card whose music is gone", async () => {
    routes["GET jukebox/cards"] = () => [card("a"), card("b")];
    routes[`GET jukebox/cards/${id("a")}`] = () => preview(card("a"));
    routes[`GET jukebox/cards/${id("b")}`] = () => new Error("This album is gone.");
    host(list);
    expect(await screen.findByText("Album · Not available")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "More for Card b" }));
    expect(screen.getByRole("menuitem", { name: /Print or export/ })).toHaveProperty(
      "disabled",
      true,
    );
    expect(screen.getByRole("menuitem", { name: /Change card/ })).toHaveProperty("disabled", false);
    fireEvent.click(screen.getByRole("menuitem", { name: /Revoke/ }));
    expect(sent("DELETE", `jukebox/cards/${id("b")}`)).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Revoke card" }));
    await waitFor(() => expect(sent("DELETE", `jukebox/cards/${id("b")}`)).toHaveLength(1));
  });

  it("only opens a real card link", async () => {
    routes["GET jukebox/cards"] = () => [];
    host(list);
    const field = await screen.findByLabelText("Open a card by its link");
    fireEvent.change(field, { target: { value: "https://example.com/card" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    expect(screen.getByText(/starts with tonearm:\/\/card\//)).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.change(field, { target: { value: ` tonearm://card/${id("c")} ` } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    expect(await screen.findByRole("dialog")).toBeTruthy();
  });
});

describe("a scanned card", () => {
  const ready = (patch: Partial<CardPreview> = {}, outputs: CardOutput[] = [room()]) => {
    routes[`GET jukebox/cards/${id("a")}`] = () => preview(card("a"), patch);
    routes["GET jukebox/outputs"] = () => outputs;
  };

  it.each([false, true])("reuses a physical scan's active session (remote %s)", async (remote) => {
    ready();
    const path = `jukebox/cards/${id("a")}/play`;
    const output = remote ? { type: "connect", player: "tv" } : null;
    routes.history_get = () => ({ paused: true });
    routes[`POST ${path}`] = () =>
      output ? { type: "started", output } : { type: "tracks", ids: [1] };
    const { onPlay } = host(null, {
      playing: !remote,
      target: remote ? { kind: "connect", id: "tv", device: { id: "tv", name: "TV" } } : null,
    });
    act(() => cardLink.receive({ type: "scan", id: id("a") }));
    await waitFor(() => expect(onPlay).toHaveBeenCalledTimes(1));
    expect(sent("POST", path)).toEqual([{ revision: 1, output, pauseHistory: true }]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });
  it("reuses a controlled shared speaker, but keeps external links on preview", async () => {
    ready();
    const path = `jukebox/cards/${id("a")}/play`;
    const output = { type: "cast", device: 4 };
    routes.history_get = () => ({ paused: false });
    routes[`POST ${path}`] = () => ({ type: "started", output });
    const { onPlay } = host(null, {
      target: {
        kind: "shared",
        id: 4,
        device: { id: "speaker", name: "Kitchen", protocol: "upnp", address: "192.168.1.5" },
      },
    });
    act(() => cardLink.receive({ type: "preview", id: id("a") }));
    expect(await screen.findByRole("dialog")).toBeTruthy();
    expect(sent("POST", path)).toEqual([]);
    act(() => cardLink.receive({ type: "scan", id: id("a") }));
    await waitFor(() => expect(onPlay).toHaveBeenCalledTimes(1));
    expect(sent("POST", path)).toEqual([{ revision: 1, output, pauseHistory: false }]);
  });

  it("keeps the picker when idle and cancels a stale scan on route change", async () => {
    ready();
    const { update } = host(null, { playing: true });
    act(() => cardLink.receive({ type: "scan", id: id("a") }));
    update({ playing: false });
    act(() => cardLink.receive({ type: "scan", id: id("a") }));
    expect(await screen.findByRole("dialog")).toBeTruthy();
    expect(sent("POST", `jukebox/cards/${id("a")}/play`)).toEqual([]);
  });
  it("scans from Library and lets one phone choose any connected player without a pairing", async () => {
    const desk = { type: "connect" as const, player: "desk" };
    const tv = { type: "connect" as const, player: "tv" };
    ready({}, [room({ output: desk, name: "Desktop" }), room({ output: tv, name: "TV" })]);
    routes.android_music_card = () => ({ scanner: true, nfc: false, enabled: false });
    const path = `jukebox/cards/${id("a")}/play`;
    routes[`POST ${path}`] = () => ({ type: "started", output: tv });
    const { onPlay } = host(<CardScanButton />, {
      android: true,
      narrow: true,
      target: { kind: "connect", id: "desk", device: { id: "desk", name: "Desktop" } },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Scan a music card" }));
    expect(invoke).toHaveBeenCalledWith("android_music_card", { request: { type: "scan" } });
    scan("a");
    expect(await screen.findByRole("radio", { name: /Desktop/ })).toHaveProperty("checked", true);
    fireEvent.click(screen.getByRole("radio", { name: /TV/ }));
    expect(sent("POST", path)).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await waitFor(() => expect(onPlay).toHaveBeenCalledTimes(1));
    expect(sent("POST", path)).toEqual([{ revision: 1, output: tv, pauseHistory: false }]);
    expect(sent("POST", "jukebox/pairings")).toHaveLength(0);
  });

  it("hides the scan shortcut on devices without cameras", async () => {
    routes.android_music_card = () => ({ scanner: false, nfc: false, enabled: false });
    await act(async () => {
      render(<CardScanButton />);
    });
    expect(screen.queryByRole("button", { name: "Scan a music card" })).toBeNull();
  });

  it("waits for sign-in, and never starts by itself", async () => {
    ready();
    const { update, onPlay } = host(null, { signedIn: false });
    scan("a");
    expect(screen.getByRole("dialog", { name: "Connect to play this card" })).toBeTruthy();
    update({ signedIn: true });
    expect(await screen.findByText("Night Drive")).toBeTruthy();
    expect(sent("POST", `jukebox/cards/${id("a")}/play`)).toHaveLength(0);
    expect(onPlay).not.toHaveBeenCalled();
  });

  it("sends the chosen output unchanged, and once", async () => {
    ready();
    let finish: (r: CardResult) => void = () => undefined;
    routes[`POST jukebox/cards/${id("a")}/play`] = () =>
      new Promise<CardResult>((r) => {
        finish = r;
      });
    const { onPlay } = host(null);
    scan("a");
    fireEvent.click(await screen.findByRole("radio", { name: /Kitchen/ }));
    const play = screen.getByRole("button", { name: "Play" });
    fireEvent.click(play);
    fireEvent.click(play);
    expect(sent("POST", `jukebox/cards/${id("a")}/play`)).toEqual([
      { revision: 1, output: { type: "cast", device: 4 }, pauseHistory: false },
    ]);
    await act(async () => finish({ type: "started", output: { type: "cast", device: 4 } }));
    expect(onPlay).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("never swaps a room that went away for another output", async () => {
    let up = true;
    ready();
    routes["GET jukebox/outputs"] = () => [
      room({ available: up }),
      room({ name: "Office", output: { type: "cast", device: 5 } }),
      room({ name: "My phone", output: { type: "connect", player: "p" }, here: true }),
    ];
    routes[`POST jukebox/cards/${id("a")}/play`] = () => {
      up = false;
      return new Error("Kitchen is not available.");
    };
    const { onPlay } = host(null);
    scan("a");
    fireEvent.click(await screen.findByRole("radio", { name: /Kitchen/ }));
    // This device is listed once, as "This device".
    expect(screen.queryByText("My phone")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(await screen.findByText("Kitchen is not available.")).toBeTruthy();
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Play" })).toHaveProperty("disabled", true),
    );
    expect(onPlay).not.toHaveBeenCalled();
  });

  it("only offers a scene where it can run", async () => {
    const scene = { type: "scene" as const, id: "s1" };
    ready(
      { selection: scene, info: { kind: "scene", title: "Dinner", subtitle: "", artworkId: null } },
      [
        room(),
        room({
          name: "Office",
          output: { type: "cast", device: 5 },
          scenes: [{ id: "s1", name: "Dinner" }],
        }),
      ],
    );
    host(null);
    scan("a");
    expect(await screen.findByRole("button", { name: "Run scene" })).toBeTruthy();
    expect(await screen.findByRole("radio", { name: /Kitchen/ })).toHaveProperty("disabled", true);
    expect(screen.getByRole("radio", { name: /Office/ })).toHaveProperty("disabled", false);
  });
});

describe("making and changing a card", () => {
  it("is private unless shared, and says who can play it", async () => {
    routes["POST jukebox/cards"] = () => preview(card("a"));
    routes[`GET jukebox/cards/${id("a")}`] = () => preview(card("a"));
    routes["GET jukebox/cards"] = () => [card("a")];
    const { useCardHost } = await import("./cardHost");
    function Make() {
      const cards = useCardHost();
      return (
        <button onClick={() => cards?.make({ type: "album", id: 7 }, "Night Drive")}>make</button>
      );
    }
    host(<Make />);
    fireEvent.click(screen.getByText("make"));
    expect(screen.getByRole("radio", { name: "Only me and my paired readers" })).toHaveProperty(
      "checked",
      true,
    );
    fireEvent.change(screen.getByLabelText("Label"), { target: { value: "x".repeat(101) } });
    expect(screen.getByRole("button", { name: "Make card" })).toHaveProperty("disabled", true);
    fireEvent.change(screen.getByLabelText("Label"), { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "Make card" }));
    await waitFor(() =>
      expect(sent("POST", "jukebox/cards")).toEqual([
        { selection: { type: "album", id: 7 }, shared: false },
      ]),
    );
  });

  it("waits for the preview before deciding a card needs replacement music", async () => {
    let finish!: (value: CardPreview) => void;
    const pending = new Promise<CardPreview>((resolve) => (finish = resolve));
    routes["GET jukebox/cards"] = () => [card("a")];
    routes[`GET jukebox/cards/${id("a")}`] = () => pending;
    host(list);
    fireEvent.click(await screen.findByRole("button", { name: "More for Card a" }));
    const change = () => screen.getByRole("menuitem", { name: /Change card/ });
    expect(change()).toHaveProperty("disabled", true);
    await act(async () => finish(preview(card("a"))));
    fireEvent.click(change());
    expect(await screen.findByLabelText("Label")).toHaveProperty("value", "Card a");
  });

  it("can still change the music when the preview is unavailable", async () => {
    routes["GET jukebox/cards"] = () => [card("a")];
    routes[`GET jukebox/cards/${id("a")}`] = () => new Error("Missing");
    host(list);
    await screen.findByText(/Album · Not available/);
    fireEvent.click(screen.getByRole("button", { name: "More for Card a" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /Change card/ }));
    expect(await screen.findByText(/Choose something new/)).toBeTruthy();
  });

  it("asks again when the card changed on another device", async () => {
    let revision = 1;
    const now = () =>
      card("a", { revision, selection: { type: "album", id: revision === 1 ? 7 : 8 } });
    routes["GET jukebox/cards"] = () => [now()];
    routes[`GET jukebox/cards/${id("a")}`] = () => preview(now());
    routes[`PUT jukebox/cards/${id("a")}`] = () => {
      if (revision > 1) return preview(card("a", { revision: 3 }));
      revision = 2;
      return new Error("The card changed. Preview it again.");
    };
    host(list);
    await screen.findByText(/Album · Night Drive/);
    fireEvent.click(screen.getByRole("button", { name: "More for Card a" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /Change card/ }));
    const editor = await screen.findByRole("dialog", { name: "Change card" });
    fireEvent.change(within(editor).getByLabelText("Label"), { target: { value: "Renamed" } });
    fireEvent.click(within(editor).getByRole("button", { name: "Change card" }));
    expect(await screen.findByText(/changed on another device/)).toBeTruthy();
    expect(sent("PUT", `jukebox/cards/${id("a")}`)).toHaveLength(1);
    // It plays something else now, so putting the old music back is confirmed first.
    fireEvent.click(within(editor).getByRole("button", { name: "Change card" }));
    expect(await screen.findByText(/Every printed copy/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Change card" }));
    await waitFor(() => expect(sent("PUT", `jukebox/cards/${id("a")}`)).toHaveLength(2));
    expect(sent("PUT", `jukebox/cards/${id("a")}`)[1]).toMatchObject({ revision: 2 });
  });
});

describe("printing", () => {
  it("repeats an ID for each copy, in order", () => {
    expect(
      cardsOf([
        { id: "b", copies: 2 },
        { id: "a", copies: 1 },
      ]),
    ).toEqual(["b", "b", "a"]);
    expect(cardFrame({ ...sheet, pages: 2 }, 0).scale).toBe(0);
  });

  it("drops late replies and exports exactly what is shown", async () => {
    routes["GET jukebox/cards"] = () => [card("a")];
    routes[`GET jukebox/cards/${id("a")}`] = () => preview(card("a"));
    const waiting: { job: PrintJob; done: (v: unknown) => void }[] = [];
    routes["POST jukebox/print"] = (job: never) => {
      const j = job as PrintJob;
      if (j.paper === "single" && !("cropMarks" in j)) return sheet;
      return new Promise((done) => waiting.push({ job: j, done }));
    };
    routes["music_card_export"] = () => "/music/Tonearm music cards.html";
    render(<CardPrintScreen initial={[id("a")]} android={false} />);
    await waitFor(() => expect(waiting).toHaveLength(1));
    fireEvent.click(screen.getByRole("radio", { name: "Postcard" }));
    await waitFor(() => expect(waiting).toHaveLength(2));
    fireEvent.click(screen.getByRole("button", { name: /Export/ }));
    const save = () => screen.getByRole("button", { name: "Save to Downloads" });
    // The first job's sheet arrives late: it isn't what is being printed any more.
    await act(async () => waiting[0]?.done({ ...sheet, html: "old" }));
    expect(save()).toHaveProperty("disabled", true);
    await act(async () => waiting[1]?.done({ ...sheet, html: "new" }));
    expect(save()).toHaveProperty("disabled", false);
    const frame = screen.getByTitle("Print preview");
    expect(frame.getAttribute("srcdoc")).toBe("new");
    expect(frame.getAttribute("sandbox")).toBe("");
    fireEvent.click(save());
    expect(await screen.findByText("/music/Tonearm music cards.html")).toBeTruthy();
    expect(vi.mocked(invoke)).toHaveBeenCalledWith("music_card_export", {
      preview: { ...sheet, html: "new" },
    });
  });

  it("offers a way out when the sheet is too large", async () => {
    routes["GET jukebox/cards"] = () => [card("a")];
    routes["POST jukebox/print"] = (job: never) =>
      (job as PrintJob).artwork ? new Error("Choose fewer cards or turn off artwork.") : sheet;
    render(<CardPrintScreen initial={[id("a")]} android={false} />);
    fireEvent.click(await screen.findByRole("button", { name: "Leave out cover art" }));
    const region = screen.getByRole("region", { name: "Sheet preview" });
    expect(await within(region).findByTitle("Print preview")).toBeTruthy();
  });
});

describe("what a card starts", () => {
  const track = (n: number) => ({ id: n }) as Track;
  const player = () => ({
    target: null,
    attach: vi.fn(async () => undefined),
    playHere: vi.fn(async () => undefined),
    playTracks: vi.fn(),
    startRadio: vi.fn(),
  });

  it("loads tracks in batches of 200, in the card's order", async () => {
    const asked: number[][] = [];
    vi.mocked(invoke).mockImplementation((_name: string, args?: unknown) => {
      const ids = ((args as { path: string }).path.split("ids=")[1] ?? "").split(",").map(Number);
      asked.push(ids);
      return Promise.resolve(ids.map(track));
    });
    const ids = Array.from({ length: 450 }, (_, i) => 1000 - i);
    expect((await loadTracks(ids)).map((t) => t.id)).toEqual(ids);
    expect(asked.map((a) => a.length)).toEqual([200, 200, 50]);
  });

  it("keeps a direct cast attached and drops a stale track lookup", async () => {
    vi.mocked(invoke).mockResolvedValue([track(1)]);
    let live = true;
    const p = {
      ...player(),
      current: () => live,
      target: {
        kind: "direct" as const,
        device: {
          id: "speaker",
          name: "Kitchen",
          protocol: "upnp" as const,
          address: "192.168.1.5",
        },
      },
    };
    const scan = () => finishCard({ type: "tracks", ids: [1] }, preview(card("a")), null, p);
    await scan();
    const pending = scan();
    live = false;
    await pending;
    expect(p.playHere).not.toHaveBeenCalled();
    expect(p.playTracks).toHaveBeenCalledTimes(1);
    expect(p.playTracks).toHaveBeenCalledWith([track(1)]);
  });

  it("plays nothing when all of its music is gone", async () => {
    vi.mocked(invoke).mockResolvedValue([]);
    const p = player();
    await expect(
      finishCard({ type: "tracks", ids: [1, 2] }, preview(card("a")), null, p),
    ).rejects.toThrow("None of this card's music is available.");
    expect(p.playTracks).not.toHaveBeenCalled();
  });

  it("follows a Tonearm player that already started", async () => {
    const p = player();
    await finishCard(
      { type: "started", output: { type: "connect", player: "p1" } },
      preview(card("a")),
      room(),
      p,
    );
    expect(p.attach).toHaveBeenCalledWith({
      kind: "connect",
      id: "p1",
      device: { id: "p1", name: "Kitchen" },
    });
    expect(p.playTracks).not.toHaveBeenCalled();
  });

  it("won't run a scene that differs from the synced one", async () => {
    const scene: Scene = { id: "s1", name: "Dinner", target: "local" };
    vi.spyOn(scenes, "get").mockResolvedValue({
      scenes: [{ ...scene, name: "Late dinner" }],
      conflict: null,
    } as unknown as SceneLibrary);
    const run = vi.spyOn(scenes, "run");
    await expect(
      finishCard(
        { type: "scene", id: "s1", definition: scene },
        preview(card("a")),
        null,
        player(),
      ),
    ).rejects.toThrow(/Sync your scenes/);
    expect(run).not.toHaveBeenCalled();
  });
});

describe("events from the phone", () => {
  it("collects a pending result once when the WebView resumes after the camera", async () => {
    let pending = false;
    routes.android_music_card = () => {
      if (!pending) return {};
      pending = false;
      return { type: "preview", id: id("b") };
    };
    const received = vi.fn();
    const stop = await androidMusicCards.subscribe(received, vi.fn());
    try {
      pending = true;
      document.dispatchEvent(new Event("visibilitychange"));
      document.dispatchEvent(new Event("visibilitychange"));
      await waitFor(() => expect(received).toHaveBeenCalledTimes(1));
      expect(received).toHaveBeenCalledWith({ type: "preview", id: id("b") });
    } finally {
      stop();
    }
  });

  it("tells a sticker problem from a scan problem", () => {
    const link = new CardLink();
    link.receive({ type: "error", message: "Scan a Tonearm music card." });
    expect(link.get()).toMatchObject({ nfc: { kind: "idle" }, problem: {} });
    link.seen();
    void link.write(id("a"));
    link.receive({ type: "waiting", id: id("a") });
    link.receive({ type: "error", message: "The tag is read-only or too small." });
    expect(link.get()).toMatchObject({ nfc: { kind: "error" }, problem: null });
    link.cancel();
    expect(link.get().nfc.kind).toBe("idle");
  });

  it("stops writing when the card is closed", () => {
    const link = new CardLink();
    void link.write(id("a"));
    link.receive({ type: "waiting", id: id("a") });
    link.cancel();
    expect(vi.mocked(invoke)).toHaveBeenLastCalledWith("android_music_card", {
      request: { type: "cancel" },
    });
  });
});

describe("the item menu", () => {
  const names = (item: Parameters<typeof menuActions>[0], library = serverSource) =>
    menuActions(
      item,
      {
        playTracks() {},
        enqueue() {},
        openAlbum() {},
        openArtist() {},
        showFolder() {},
        makeCard() {},
      },
      () => undefined,
      () => undefined,
      undefined,
      library,
    )
      .flat()
      .filter((a) => a.label === "Make music card…");
  const album = {
    kind: "album",
    album: { id: 7, title: "Night Drive", artist: { id: 1, name: "The Examples" } },
  } as Parameters<typeof menuActions>[0];

  it("makes cards from server albums, and needs the server", () => {
    expect(names(album)).toMatchObject([{ label: "Make music card…" }]);
    expect(names(album)[0]?.disabled).toBeFalsy();
    expect(names(album, { ...serverSource, kind: "device" })).toHaveLength(0);
    expect(names(album, { ...serverSource, kind: "offline" })[0]?.disabled).toBe(true);
  });
});

describe("readers", () => {
  it("builds the command for the server's address", () => {
    expect(readerCommands("keyboard", "http://tonearm.local:8350/")).toBe(
      "python3 integrations/reader/reader.py http://tonearm.local:8350 --scanner",
    );
    expect(readerCommands("nfc", "http://tonearm.local:8350")).toContain("--nfc usb");
    expect(readerCommands("manual", "https://[::1]/Sam's Music/")).toBe(
      "python3 integrations/reader/reader.py 'https://[::1]/Sam'\\''s Music'",
    );
  });

  it("redirects an existing reader without a new key", async () => {
    const policy = { type: "reader", name: "Scanner", output: room().output, pauseHistory: true };
    const office = room({ name: "Office", output: { type: "connect", player: "office" } });
    routes["GET jukebox/pairings"] = () => [{ id: id("b"), createdAt: 1, policy }];
    routes["GET jukebox/outputs"] = () => [room(), office];
    render(<CardReadersSection url="http://tonearm.local:8350" narrow onCards={() => undefined} />);
    fireEvent.click(await screen.findByRole("button", { name: "Change output for Scanner" }));
    expect(await screen.findByRole("radio", { name: /Kitchen/ })).toHaveProperty("checked", true);
    fireEvent.click(screen.getByRole("radio", { name: /Office/ }));
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sent("PUT", "jukebox/pairings/" + id("b"))).toEqual([
      { ...policy, output: office.output },
    ]);
    expect(sent("POST", "jukebox/pairings")).toHaveLength(0);
  });

  it("shows the key once", async () => {
    routes["GET jukebox/pairings"] = () => [];
    routes["GET jukebox/outputs"] = () => [
      room(),
      room({ name: "Office", output: { type: "cast", device: 5 }, available: false }),
    ];
    routes["POST jukebox/pairings"] = () => ({
      id: id("d"),
      createdAt: 1,
      policy: {},
      token: "tar_example",
    });
    render(
      <CardReadersSection
        url="http://tonearm.local:8350"
        narrow={false}
        onCards={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Pair a reader" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: " Kitchen reader " } });
    expect(await screen.findByRole("radio", { name: /Office/ })).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByRole("radio", { name: /Kitchen/ }));
    fireEvent.click(screen.getByRole("button", { name: "Pair reader" }));
    expect(await screen.findByText("tar_example")).toBeTruthy();
    expect(sent("POST", "jukebox/pairings")).toEqual([
      {
        type: "reader",
        name: "Kitchen reader",
        output: { type: "cast", device: 4 },
        pauseHistory: false,
      },
    ]);
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(screen.queryByText("tar_example")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Pair a reader" }));
    expect(screen.queryByText("tar_example")).toBeNull();
  });
});
