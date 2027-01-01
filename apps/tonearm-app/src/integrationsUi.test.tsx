import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { IntegrationStatus, PodcastSubscription } from "@tonearm/design";

const ipc = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: ipc.invoke,
  isTauri: () => true,
  convertFileSrc: (p: string) => p,
  Channel: vi.fn(),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(() => undefined)),
  emit: vi.fn(),
}));

const { NoticeProvider, NoticeStore } = await import("./notices");
const { IntegrationSettings } = await import("./IntegrationSettings");
const { ListenBrainzPicks } = await import("./ListenBrainzPicks");
const { DiscogsEdition } = await import("./DiscogsEdition");
const { ProviderScreen, StreamingScreen } = await import("./Streaming");

HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
};
HTMLDialogElement.prototype.close = function () {
  this.open = false;
};

const linked = {
  linked: true as const,
  username: "listener",
  sharing: true,
  generation: "g1",
  since: 1,
  pending: 2,
  lastSent: null,
  retryAt: null,
  error: null,
};
const feed: PodcastSubscription = {
  id: "f1",
  title: "Night Signals",
  author: "Ada",
  artworkId: null,
  episodes: 12,
  refreshed: Date.now() - 7_200_000,
  nextRefresh: Date.now() + 3_600_000,
  failed: false,
};
const snapshot = (change: Partial<IntegrationStatus> = {}): IntegrationStatus => ({
  listenBrainz: { linked: false, sharing: false, pending: 0, generation: null },
  podcasts: { enabled: true, feeds: [] },
  discogs: { linked: false, canManage: false },
  ...change,
});

type Reply = unknown;
let calls: [string, Record<string, unknown>][];
let integration: Record<string, Reply | ((body: Record<string, unknown>) => Reply)>;
let native: Record<string, Reply | ((args: Record<string, unknown>) => Reply)>;
const answer = (r: unknown, args: Record<string, unknown>) =>
  Promise.resolve().then(() => (typeof r === "function" ? (r as (a: unknown) => Reply)(args) : r));

beforeEach(() => {
  calls = [];
  integration = { status: snapshot() };
  native = { device_listens_get: { generation: null, pending: 0 }, history_get: { paused: false } };
  ipc.invoke.mockImplementation((cmd: string, args: Record<string, unknown> = {}) => {
    const body = args.body as Record<string, unknown> | undefined;
    if (cmd === "api_send" && body) {
      calls.push([String(body.type), body]);
      return answer(integration[String(body.type)], body);
    }
    calls.push([cmd, args]);
    return answer(native[cmd], args);
  });
});
afterEach(cleanup);

const sent = (name: string) => calls.filter(([n]) => n === name).map(([, a]) => a);
const box = (name: RegExp) => screen.getByRole<HTMLInputElement>("checkbox", { name });
const settle = () => act(async () => void (await new Promise((r) => setTimeout(r, 0))));

describe("ListenBrainz settings", () => {
  it("links with a masked token that is cleared at once and never turns sharing on", async () => {
    integration.listenBrainzLink = snapshot({
      listenBrainz: { ...linked, sharing: false, generation: null, pending: 0 },
    });
    render(<IntegrationSettings account="a" desktop={false} />);
    const field = await screen.findByLabelText<HTMLInputElement>("User token");
    expect(field.type).toBe("password");
    fireEvent.change(field, { target: { value: " secret-token " } });
    fireEvent.click(screen.getByRole("button", { name: "Link account" }));
    expect(field.value).toBe("");
    await screen.findByText("listener");
    expect(sent("listenBrainzLink")).toEqual([{ type: "listenBrainzLink", token: "secret-token" }]);
    expect(box(/Share server music/).checked).toBe(false);
    expect(screen.queryByRole("checkbox", { name: /Also share/ })).toBeNull();
    expect(sent("listenBrainzSharing")).toEqual([]);
    expect(document.body.innerHTML).not.toContain("secret-token");
  });

  it("clears the token when linking fails, and says why", async () => {
    integration.listenBrainzLink = () =>
      Promise.reject("ListenBrainz couldn't validate that token.");
    render(<IntegrationSettings account="a" desktop={false} />);
    const field = await screen.findByLabelText<HTMLInputElement>("User token");
    fireEvent.change(field, { target: { value: "secret-token" } });
    fireEvent.click(screen.getByRole("button", { name: "Link account" }));
    expect((await screen.findByRole("alert")).textContent).toContain("couldn't validate");
    expect(field.value).toBe("");
    // Nothing on this device changes for a token that wasn't accepted.
    expect(sent("device_listens_set")).toEqual([]);
  });

  it("shows this device as sharing only for the current consent, and never opts in by itself", async () => {
    integration.status = snapshot({ listenBrainz: linked });
    native.device_listens_get = { generation: "old", pending: 0 };
    native.device_listens_set = (a: Record<string, unknown>) => ({ ...a, pending: 0 });
    render(<IntegrationSettings account="a" desktop={false} />);
    const device = await screen.findByRole<HTMLInputElement>("checkbox", { name: /Also share/ });
    expect(device.checked).toBe(false);
    expect(sent("device_listens_set")).toEqual([]);
    fireEvent.click(device);
    await waitFor(() => expect(box(/Also share/).checked).toBe(true));
    expect(sent("device_listens_set")).toEqual([{ generation: "g1" }]);
  });

  it("withdraws this device before turning account sharing off or unlinking", async () => {
    integration.status = snapshot({ listenBrainz: linked });
    integration.listenBrainzSharing = snapshot({
      listenBrainz: { ...linked, sharing: false, generation: null },
    });
    native.device_listens_get = { generation: "g1", pending: 3 };
    native.device_listens_set = { generation: null, pending: 0 };
    render(<IntegrationSettings account="a" desktop={false} />);
    await screen.findByText("3 plays");
    fireEvent.click(box(/Share server music/));
    await waitFor(() => expect(box(/Share server music/).checked).toBe(false));
    const order = calls.map(([n]) => n).filter((n) => /set$|Sharing$/.test(n));
    expect(order).toEqual(["device_listens_set", "listenBrainzSharing"]);
    expect(sent("device_listens_set")).toEqual([{ generation: null }]);
  });

  it("does not defer a sharing change across an account switch", async () => {
    integration.status = snapshot({ listenBrainz: linked });
    integration.listenBrainzSharing = snapshot({
      listenBrainz: { ...linked, sharing: false, generation: null },
    });
    native.device_listens_get = { generation: "g1", pending: 3 };
    let finish!: () => void;
    native.device_listens_set = new Promise((resolve) => {
      finish = () => resolve({ generation: null, pending: 0 });
    });
    const view = render(<IntegrationSettings account="a" desktop={false} />);
    await screen.findByText("3 plays");
    fireEvent.click(box(/Share server music/));
    const beforeSwitch = sent("listenBrainzSharing");
    integration.status = snapshot();
    view.rerender(<IntegrationSettings account="b" desktop={false} />);
    await screen.findByLabelText("User token");
    await act(async () => finish());
    expect(sent("listenBrainzSharing")).toEqual(beforeSwitch);
    expect(beforeSwitch).toHaveLength(1);
    expect(screen.queryByRole("checkbox", { name: /Share server music/ })).toBeNull();
  });

  it("explains a rejected token and an outage", async () => {
    integration.status = snapshot({ listenBrainz: { ...linked, error: "relink" } });
    const view = render(<IntegrationSettings account="a" desktop={false} />);
    await screen.findByText(/no longer accepts your token/);
    expect(screen.queryByRole("button", { name: "Send now" })).toBeNull();
    view.unmount();
    integration.status = snapshot({ listenBrainz: { ...linked, error: "retry" } });
    integration.listenBrainzRetry = snapshot({ listenBrainz: { ...linked, pending: 0 } });
    render(<IntegrationSettings account="a" desktop={false} />);
    fireEvent.click(await screen.findByRole("button", { name: "Send now" }));
    await waitFor(() => expect(screen.queryByText(/couldn’t be reached/)).toBeNull());
    screen.getByText("0 plays");
  });

  it("offers nothing on a server without the route", async () => {
    integration.status = () => Promise.reject("The server answered with status 404.");
    render(<IntegrationSettings account="a" desktop={false} />);
    await screen.findByText(/Update your Tonearm server/);
    expect(screen.queryByLabelText("User token")).toBeNull();
  });

  it("drops a reply for an account that was switched away from", async () => {
    let late: (s: IntegrationStatus) => void = () => undefined;
    integration.status = () => new Promise((r) => (late = r));
    const view = render(<IntegrationSettings account="a" desktop={false} />);
    await settle();
    const first = late;
    integration.status = snapshot();
    view.rerender(<IntegrationSettings account="b" desktop={false} />);
    await screen.findByLabelText("User token");
    await act(async () => first(snapshot({ listenBrainz: linked })));
    expect(screen.queryByText("listener")).toBeNull();
  });

  it("lets people leave podcasts an admin turned off", async () => {
    integration.status = snapshot({ podcasts: { enabled: false, feeds: [feed] } });
    integration.podcastRemove = snapshot({ podcasts: { enabled: false, feeds: [] } });
    render(<IntegrationSettings account="a" desktop={false} />);
    fireEvent.click(await screen.findByRole("button", { name: "Manage Night Signals" }));
    expect(screen.queryByRole("button", { name: "Refresh now" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Unsubscribe" }));
    fireEvent.click(screen.getByRole("button", { name: "Unsubscribe" }));
    await waitFor(() => expect(screen.queryByText("Night Signals")).toBeNull());
    expect(sent("podcastRemove")).toEqual([{ type: "podcastRemove", id: "f1" }]);
  });
});

describe("Discord", () => {
  const defaultApplicationId = "1588200116530061496";
  const defaults = {
    enabled: false,
    applicationId: defaultApplicationId,
    defaultApplicationId,
    status: "disabled",
  };

  it("uses the bundled application with one opt-in and no server or developer setup", async () => {
    native.discord_get = defaults;
    native.discord_set = (a: Record<string, unknown>) => ({
      ...defaults,
      ...a,
      status: "unavailable",
    });
    render(<IntegrationSettings account={null} desktop />);
    const toggle = await screen.findByRole<HTMLInputElement>("checkbox", { name: /on Discord/ });
    expect(toggle.checked).toBe(false);
    expect(screen.queryByLabelText("Discord application ID")).toBeNull();
    expect(screen.queryByText(/developer portal/)).toBeNull();
    expect(sent("discord_set")).toHaveLength(0);
    fireEvent.click(toggle);
    await screen.findByText(/Can’t reach Discord/);
    expect(sent("discord_set")).toEqual([{ enabled: true, applicationId: defaultApplicationId }]);
    expect(sent("status")).toHaveLength(0);
  });

  it("distinguishes Discord receiving a track from displaying it on the profile", async () => {
    native.discord_get = {
      ...defaults,
      enabled: true,
      status: "active",
    };
    render(<IntegrationSettings account={null} desktop />);
    const status = await screen.findByRole("status");
    expect(status.textContent).toContain("Discord received the current track");
    expect(status.textContent).toContain("Activity Sharing");
  });

  it("preserves every digit of a custom ID and can reset to the build default without sharing", async () => {
    const build = {
      ...defaults,
      applicationId: "123456789012345678",
      defaultApplicationId: "123456789012345678",
    };
    native.discord_get = build;
    native.discord_set = (a: Record<string, unknown>) => ({ ...build, ...a });
    render(<IntegrationSettings account={null} desktop />);
    fireEvent.click(await screen.findByRole("button", { name: "Advanced" }));
    const field = screen.getByLabelText<HTMLInputElement>("Discord application ID");
    const custom = "12345678901234567891";
    fireEvent.change(field, { target: { value: custom } });
    fireEvent.click(screen.getByRole("button", { name: "Save ID" }));
    fireEvent.click(await screen.findByRole("button", { name: "Use default" }));
    await waitFor(() => expect(field.value).toBe(build.defaultApplicationId));
    expect(sent("discord_set")).toEqual([
      { enabled: false, applicationId: custom },
      { enabled: false, applicationId: build.defaultApplicationId },
    ]);
  });

  it("turns off sharing with the saved ID even while editing a replacement", async () => {
    const saved = {
      ...defaults,
      enabled: true,
      applicationId: "1234567890123456789",
      status: "connected",
    };
    native.discord_get = saved;
    native.discord_set = { ...saved, enabled: false, status: "disabled" };
    render(<IntegrationSettings account={null} desktop />);
    fireEvent.click(await screen.findByRole("button", { name: /Advanced/ }));
    const field = screen.getByLabelText<HTMLInputElement>("Discord application ID");
    fireEvent.change(field, { target: { value: "123" } });
    fireEvent.click(box(/on Discord/));
    await waitFor(() => expect(box(/on Discord/).checked).toBe(false));
    expect(sent("discord_set")).toEqual([{ enabled: false, applicationId: saved.applicationId }]);
  });

  it("stays off phones", async () => {
    render(<IntegrationSettings account="a" desktop={false} />);
    await screen.findByLabelText("User token");
    expect(sent("discord_get")).toEqual([]);
  });
});

const ref = (name: string) => ({ id: 1, name });
const track = (id: number, title: string, extra = {}) => ({
  id,
  title,
  artist: ref("Ada"),
  albumArtist: ref("Ada"),
  album: ref("Night Signals"),
  durationMs: 200_000,
  artworkId: null,
  format: null,
  ...extra,
});

describe("Discover", () => {
  it("asks ListenBrainz only on request and plays only library matches", async () => {
    integration.status = snapshot({ listenBrainz: linked });
    integration.listenBrainzDiscover = {
      recommended: 25,
      tracks: [track(1, "Harbour"), track(2, "Lantern")],
      recent: [{ title: "Elsewhere", artist: "Bo", album: null, startedAt: Date.now() }],
      recentUnavailable: false,
    };
    const onPlay = vi.fn();
    render(<ListenBrainzPicks onPlay={onPlay} />);
    const get = await screen.findByRole("button", { name: "Get recommendations" });
    expect(sent("listenBrainzDiscover")).toEqual([]);
    fireEvent.click(get);
    await screen.findByText("2 of 25 recommendations are in your library.");
    fireEvent.click(screen.getByRole("button", { name: "Play recommendations" }));
    expect(onPlay.mock.calls[0]?.[0]).toHaveLength(2);
    expect(screen.getByText("Elsewhere").closest("button")).toBeNull();
  });

  it("tells no match from no recommendations", async () => {
    integration.status = snapshot({ listenBrainz: linked });
    const empty = { recommended: 9, tracks: [], recent: [], recentUnavailable: true };
    integration.listenBrainzDiscover = empty;
    render(<ListenBrainzPicks onPlay={() => undefined} />);
    fireEvent.click(await screen.findByRole("button", { name: "Get recommendations" }));
    await screen.findByText(/None of the 9/);
    screen.getByText(/recent listens couldn’t be loaded/);
    integration.listenBrainzDiscover = { ...empty, recommended: 0 };
    fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    await screen.findByText(/no recommendations for you yet/);
  });

  it("stays hidden until an account is linked", async () => {
    const { container } = render(<ListenBrainzPicks onPlay={() => undefined} />);
    await settle();
    expect(container.textContent).toBe("");
  });
});

const podcasts = {
  provider: "podcasts" as const,
  enabled: true,
  configured: true,
  access: "playback" as const,
  linked: false,
  username: null,
  quality: null,
  collections: ["subscriptions"],
  capabilities: ["queue"],
};
const streaming = (onOpen = vi.fn()) =>
  render(
    <StreamingScreen
      statuses={[podcasts]}
      picker={null}
      narrow={false}
      query=""
      onQuery={() => undefined}
      onOpen={onOpen}
      currentId={null}
      onPlay={() => undefined}
    />,
  );

describe("Podcasts", () => {
  it("adds a feed through a masked field and shows it", async () => {
    integration.podcastAdd = snapshot({ podcasts: { enabled: true, feeds: [feed] } });
    const onOpen = vi.fn();
    streaming(onOpen);
    fireEvent.click(await screen.findByRole("button", { name: "Add podcast" }));
    const link = screen.getByLabelText<HTMLInputElement>("Feed link");
    expect(link.type).toBe("password");
    fireEvent.change(link, { target: { value: "https://example.org/rss?key=private" } });
    fireEvent.submit(link.closest("form") as HTMLFormElement);
    expect(link.value).toBe("");
    fireEvent.click(await screen.findByRole("button", { name: /^Night Signals/ }));
    expect(onOpen).toHaveBeenCalledWith(
      expect.objectContaining({ provider: "podcasts", kind: "album", id: "f1" }),
    );
    expect(document.body.innerHTML).not.toContain("private");
  });

  it("shows a failed refresh beside the last good one", async () => {
    integration.status = snapshot({
      podcasts: { enabled: true, feeds: [{ ...feed, failed: true }] },
    });
    integration.podcastRefresh = () => Promise.reject("Couldn't reach this feed.");
    streaming();
    await screen.findByText(/Last refresh failed · Updated 2 h ago/);
    fireEvent.click(screen.getByRole("button", { name: "Manage Night Signals" }));
    fireEvent.click(screen.getByRole("button", { name: "Refresh now" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Couldn't reach this feed.");
    expect(sent("status").length).toBeGreaterThan(1);
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    fireEvent.click(screen.getByRole("button", { name: "Add podcast" }));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("forgets an unsubmitted subscription link on cancel", async () => {
    streaming();
    fireEvent.click(await screen.findByRole("button", { name: "Add podcast" }));
    fireEvent.change(screen.getByLabelText("Feed link"), {
      target: { value: "https://example.org/rss?key=private" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    fireEvent.click(screen.getByRole("button", { name: "Add podcast" }));
    expect(screen.getByLabelText<HTMLInputElement>("Feed link").value).toBe("");
    expect(sent("podcastAdd")).toEqual([]);
  });

  it("lists episodes with dates and leaves out a length it doesn't know", async () => {
    const item = (id: number, title: string, durationMs: number) => ({
      provider: "podcasts",
      kind: "track",
      id: `e${id}`,
      title,
      subtitle: "Night Signals",
      artworkId: null,
      artwork: null,
      durationMs: durationMs || null,
      publishedAt: Date.UTC(2026, 10, 3, 12),
      live: false,
      stream: null,
      track: track(id, title, {
        durationMs,
        provider: { provider: "podcasts", id: `e${id}`, live: false },
      }),
    });
    native.api_get = { items: [item(1, "Harbour", 200_000), item(2, "Lantern", 0)], next: null };
    render(
      <ProviderScreen
        place={{ provider: "podcasts", kind: "album", id: "f1", title: "Night Signals" }}
        onOpen={() => undefined}
        currentId={null}
        onPlay={() => undefined}
      />,
    );
    const known = (await screen.findByText("Harbour")).closest("li") as HTMLElement;
    expect(known.textContent).toContain(
      `Ada · ${new Date(2026, 10, 3).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" })}`,
    );
    expect(known.textContent).toContain("3:20");
    expect(screen.getByText("Lantern").closest("li")?.textContent).not.toContain("0:00");
    screen.getByText("Podcast");
    screen.getByRole("list", { name: "Episodes in Night Signals" });
    screen.getByText(/shared room/);
    expect(screen.queryByRole("button", { name: "Shuffle" })).toBeNull();
  });
});

describe("Discogs edition", () => {
  const release = {
    id: 7,
    url: "https://www.discogs.com/release/7",
    title: "Night Signals",
    year: 1994,
    country: "UK",
    released: "1994-03-01",
    artists: [{ name: "Ada (2)", role: null, tracks: null }],
    credits: [{ name: "Bo", role: "Mastered By", tracks: null }],
    genres: ["Electronic"],
    styles: [],
    labels: [{ name: "Harbour Records", catalogueNumber: "HR 7" }],
    formats: [{ name: "Vinyl", quantity: "2", descriptions: ["LP"] }],
    tracks: [{ title: "Lantern", position: "A1", duration: "3:20", artists: [], credits: [] }],
  };

  it("shows the edition with its source, and opens the link outside the app", async () => {
    integration.discogsRelease = { release };
    render(<DiscogsEdition albumId={4} />);
    const link = await screen.findByRole("link", { name: "Data provided by Discogs." });
    expect(link.getAttribute("href")).toBe(release.url);
    fireEvent.click(link);
    expect(sent("open_link")).toEqual([{ url: release.url }]);
    fireEvent.click(screen.getByRole("button", { name: "Show track list and credits" }));
    screen.getByText("Lantern");
    screen.getByText("Mastered By");
    screen.getByText(/not affiliated with, sponsored or endorsed by Discogs/);
    screen.getByText("Ada");
  });

  it("reports a failed link when the WebView has no clipboard", async () => {
    integration.discogsRelease = { release };
    native.open_link = () => Promise.reject("No browser");
    const notices = new NoticeStore();
    render(
      <NoticeProvider value={notices}>
        <DiscogsEdition albumId={4} />
      </NoticeProvider>,
    );
    fireEvent.click(await screen.findByRole("link", { name: "Data provided by Discogs." }));
    await settle();
    expect(notices.getSnapshot()[0]?.tone).toBe("problem");
    notices.dismiss("open-link");
  });

  it("is hidden without a match and when the server can't say", async () => {
    integration.discogsRelease = { release: null };
    const view = render(<DiscogsEdition albumId={4} />);
    await settle();
    expect(view.container.textContent).toBe("");
    view.unmount();
    integration.discogsRelease = () => Promise.reject("Couldn't reach the service.");
    const failed = render(<DiscogsEdition albumId={5} />);
    await settle();
    expect(failed.container.textContent).toBe("");
  });
});
