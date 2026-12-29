import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { AlbumDetail } from "./api";
import type { Finding, PendingMove } from "./management";
import { Backups } from "./pages/Backups";
import { AlbumEditions } from "./pages/Editions";
import { FolderDetails } from "./pages/FolderDetails";
import { Health } from "./pages/Health";
import { Moves } from "./pages/Moves";

type Answer = (query: URLSearchParams, body: unknown) => unknown;

/** Maps "METHOD /path" to a body, or to a Response for other statuses. */
function fakeServer(routes: Record<string, Answer>) {
  const calls: { key: string; query: URLSearchParams; body: unknown }[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = new URL(String(input), "http://localhost");
      const key = `${init?.method ?? "GET"} ${url.pathname.replace("/api/v1", "")}`;
      const body: unknown = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ key, query: url.searchParams, body });
      const answer = routes[key]?.(url.searchParams, body);
      if (answer instanceof Response) return answer;
      return answer === undefined
        ? Response.json({ error: { code: "not_found", message: `No ${key}` } }, { status: 404 })
        : Response.json(answer);
    }),
  );
  return { calls, of: (key: string) => calls.filter((c) => c.key === key) };
}
const done = () => new Response(null, { status: 204 });

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const finding: Finding = {
  id: "opaque/+id",
  kind: "duplicateFile",
  severity: "warning",
  uncertain: false,
  rootId: 1,
  folder: "Lena Osk & Co",
  path: "Lena Osk & Co/01.flac",
  relatedPath: "Copies/01.flac",
  trackId: 4,
  albumId: 9,
  album: "Quiet Machinery",
  evidence: "The files have the same bytes.",
  scannedAt: 10,
};

describe("Health", () => {
  it("keeps the exact folder filter when opening a root group", async () => {
    const example = { ...finding, folder: "" };
    const server = fakeServer({
      "GET /library/health": (q) => ({
        items:
          q.get("groupBy") === "none"
            ? [example]
            : [{ filter: { root: 1, path: "", exactFolder: true }, count: 1, example }],
        total: 1,
        findings: 1,
      }),
    });
    render(<Health onOpenAlbum={vi.fn()} />);
    fireEvent.click(screen.getByText("Folder"));
    fireEvent.click(await screen.findByRole("button", { name: /Top of the library folder/ }));
    await screen.findByText("Exact copy", { selector: "strong" });
    const query = server.of("GET /library/health").at(-1)?.query;
    expect(query?.get("root")).toBe("1");
    expect(query?.get("exactFolder")).toBe("true");
  });

  it("opens a group with its filter, dismisses the evidence and rescans the folder", async () => {
    const server = fakeServer({
      "GET /library/health": (q) =>
        q.get("groupBy") === "none"
          ? {
              items: [
                finding,
                { ...finding, id: "2", uncertain: true, kind: "possibleLossySource" },
              ],
              total: 2,
              findings: 2,
              lastScanAt: 100,
            }
          : {
              items: [{ filter: { severity: "warning" }, count: 2, example: finding }],
              total: 1,
              findings: 2,
              lastScanAt: 100,
            },
      "PUT /library/health/dismiss": done,
      "POST /scans": () => ({ id: 1 }),
    });
    const open = vi.fn();
    render(<Health onOpenAlbum={open} />);
    fireEvent.click(await screen.findByRole("button", { name: /Warnings.*2 findings/ }));
    expect(await screen.findByText("Possible: lossy source")).toBeTruthy();
    expect(screen.getAllByText("and Copies/01.flac")).toHaveLength(2);
    const query = server.of("GET /library/health").at(-1)?.query;
    expect(query?.get("severity")).toBe("warning");
    expect(query?.get("offset")).toBe("0");

    fireEvent.click(screen.getAllByRole("button", { name: /^Open album/ })[0] as HTMLElement);
    expect(open).toHaveBeenCalledWith(9);
    fireEvent.click(screen.getAllByRole("button", { name: /^Rescan/ })[0] as HTMLElement);
    await screen.findByText(/Scanning Lena Osk & Co/);
    expect(server.of("POST /scans")[0]?.body).toEqual({
      full: true,
      root: 1,
      path: "Lena Osk & Co",
    });
    fireEvent.click(screen.getByRole("button", { name: /^Dismiss Exact copy/ }));
    await waitFor(() =>
      expect(screen.queryByText("Exact copy", { selector: "strong" })).toBeNull(),
    );
    expect(server.of("PUT /library/health/dismiss")[0]?.body).toEqual({
      id: "opaque/+id",
      dismissed: true,
    });
  });
});

const move = (id: string, from: string, to: string, ambiguous = false): PendingMove => ({
  id,
  fromRoot: 1,
  fromPath: from,
  toRoot: 1,
  toPath: to,
  digest: "d",
  ambiguous,
  offsets: [0],
});

describe("Moves", () => {
  const moves = [
    move("a", "/m/Old/1.flac", "/m/New/1.flac"),
    move("b", "/m/Old/2.flac", "/m/New/2.flac"),
    move("x", "/m/Old/3.flac", "/m/New/3.flac", true),
    move("y", "/m/Old/3.flac", "/m/New/4.flac", true),
  ];
  const box = (name: string | RegExp) =>
    screen.getByRole<HTMLInputElement>("checkbox", { name, hidden: true });

  it("closes a pending decision when a rescan changes the pairs", async () => {
    const socket: { onmessage?: (e: { data: string }) => void; close: () => void } = {
      close: vi.fn(),
    };
    vi.stubGlobal("WebSocket", function () {
      return socket;
    });
    let left = moves;
    const server = fakeServer({ "GET /library/moves": () => ({ moves: left }) });
    render(<Moves />);
    const choose = await screen.findByRole("button", { name: /Treat as different/ });
    const dialog = screen.getByText("Remove old, add new").closest("dialog");
    if (!dialog) throw new Error("Missing confirmation");
    dialog.showModal = () => {
      dialog.open = true;
    };
    dialog.close = () => {
      dialog.open = false;
    };
    fireEvent.click(choose);
    expect(dialog.open).toBe(true);
    left = [move("c", "/m/Other/5.flac", "/m/New/5.flac")];
    act(() => socket.onmessage?.({ data: JSON.stringify({ status: "completed" }) }));
    await screen.findByRole("button", { name: "Link 1 file" });
    expect(dialog.open).toBe(false);
    expect(server.of("POST /library/moves")).toHaveLength(0);
  });

  it("leaves ambiguous pairs to the admin and links the rest together", async () => {
    let left = moves;
    const server = fakeServer({
      "GET /library/moves": () => ({ moves: left }),
      "POST /library/moves": () => {
        left = [];
        return { scanId: 7, reviewed: 3 };
      },
      "GET /scans/7": () => ({ id: 7, status: "completed", errors: 1, message: "Check a file." }),
    });
    render(<Moves />);
    await screen.findByRole("button", { name: "Link 2 files" });
    expect(box("3.flac to 3.flac").checked).toBe(false);
    fireEvent.click(box("3.flac to 3.flac"));
    fireEvent.click(box("3.flac to 4.flac"));
    expect(box("3.flac to 3.flac").checked).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Link 3 files" }));
    await screen.findByText("3 files reviewed. 1 file couldn't be read. Check a file.");
    expect(server.of("POST /library/moves")[0]?.body).toEqual({
      action: "relink",
      ids: ["a", "b", "y"],
    });
  });

  it("reads the pairs again after a conflict", async () => {
    const server = fakeServer({
      "GET /library/moves": () => ({ moves }),
      "POST /library/moves": () =>
        Response.json(
          { error: { code: "conflict", message: "The files changed." } },
          { status: 409 },
        ),
    });
    render(<Moves />);
    fireEvent.click(await screen.findByRole("button", { name: "Link 2 files" }));
    await screen.findByText("The files changed.");
    await waitFor(() => expect(server.of("GET /library/moves")).toHaveLength(2));
  });
});

describe("FolderDetails", () => {
  it("saves every setting and loads older changes", async () => {
    const change = (id: number) => ({
      id,
      rootId: 1,
      path: `/m/A&B/${id}.flac`,
      previous: null,
      kind: "added",
      at: 5,
    });
    const server = fakeServer({
      "GET /library/folders/activity": (q) => ({
        roots: [],
        changes: q.get("before")
          ? [change(1)]
          : Array.from({ length: 20 }, (_, i) => change(40 - i)),
      }),
      "PUT /library/folders/settings": (_q, body) => body,
    });
    const saved = vi.fn();
    render(
      <FolderDetails
        folder={{ rootId: 1, path: "A&B", name: "A&B", trackCount: 2, artworkId: 4 }}
        covers={[4, 5]}
        onClose={() => {}}
        onSaved={saved}
      />,
    );
    fireEvent.change(screen.getByLabelText("Description"), { target: { value: "Live takes" } });
    fireEvent.click(screen.getByRole("radio", { name: "Cover 2 from this folder", hidden: true }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Shuffle by default", hidden: true }));
    fireEvent.click(screen.getByRole("button", { name: "Save details", hidden: true }));
    await waitFor(() => expect(saved).toHaveBeenCalled());
    expect(server.of("PUT /library/folders/settings")[0]?.body).toEqual({
      rootId: 1,
      path: "A&B",
      description: "Live takes",
      artworkId: 5,
      playOrder: "album",
      recursive: true,
      shuffle: true,
      excludedFromDiscovery: false,
    });
    fireEvent.click(
      await screen.findByRole("button", { name: "Show older changes", hidden: true }),
    );
    await screen.findByText("/m/A&B/1.flac");
    expect(server.of("GET /library/folders/activity").at(-1)?.query.get("before")).toBe("21");
  });
});

describe("Backups", () => {
  it("keeps the last success beside a later failure and shows how to restore", async () => {
    const server = fakeServer({
      "GET /library/backups": () => ({
        directory: "/backups",
        directoryError: null,
        running: false,
        schedule: {
          enabled: true,
          intervalHours: 24,
          retain: 7,
          lastAttempt: 200_000,
          lastSuccess: 100_000,
          lastError: "The disk is full.",
        },
        nextAt: 0,
        snapshots: [{ id: "snap.sqlite", createdAt: 100_000, bytes: 2048 }],
      }),
      "PUT /library/backups": done,
      "GET /library/backups/snap.sqlite/preview": () => ({
        id: "snap.sqlite",
        createdAt: 100_000,
        sha256: "abc",
        counts: { tracks: 1200 },
        mounts: [{ path: "/music", available: false }],
        replaces: ["config.toml"],
        includes: ["Playlists"],
        excludes: ["Music files"],
        reentry: ["Sign in again"],
      }),
    });
    render(<Backups />);
    expect(await screen.findByText(/The disk is full\./)).toBeTruthy();
    expect(screen.queryByText("None yet")).toBeNull();
    expect(screen.getByText("Within a minute")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Snapshots to keep"), { target: { value: "400" } });
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save schedule" }).disabled).toBe(
      true,
    );
    fireEvent.change(screen.getByLabelText("Snapshots to keep"), { target: { value: "14" } });
    fireEvent.click(screen.getByRole("button", { name: "Save schedule" }));
    await screen.findByText("Schedule saved.");
    expect(server.of("PUT /library/backups")[0]?.body).toEqual({
      enabled: true,
      intervalHours: 24,
      retain: 14,
    });
    fireEvent.click(screen.getByRole("button", { name: /^Check the snapshot/ }));
    expect(await screen.findByText("tonearm-server restore 'snap.sqlite' 'abc'")).toBeTruthy();
    expect(screen.getByText("Not found on this server")).toBeTruthy();
  });
});

describe("Editions on an album", () => {
  it("groups a suggested edition once one is preferred", async () => {
    const edition = (id: number) => ({
      id,
      title: `Album ${id}`,
      artist: "Lena Osk",
      year: 2001,
      manual: id === 1,
      artworkId: null,
      loudnessLufs: null,
      truePeakDb: null,
      tracks: [],
    });
    const server = fakeServer({
      "GET /library/editions": () => ({
        groups: [],
        suggestions: [{ albumIds: [1, 2], reason: "artistTitle" }],
      }),
      "POST /library/editions/compare": (_q, body) => ({
        albums: (body as { albumIds: number[] }).albumIds.map(edition),
      }),
      "PUT /library/editions": () => ({ id: 3 }),
      "DELETE /library/editions/split/1": done,
    });
    const gone = vi.fn();
    render(
      <AlbumEditions
        album={{ id: 1, title: "Album 1", tracks: [] } as unknown as AlbumDetail}
        onChanged={() => {}}
        onOpenAlbum={() => {}}
        onGone={gone}
      />,
    );
    await screen.findByText(/Suggested/);
    fireEvent.click(screen.getByRole("button", { name: "Group editions…" }));
    const save = await screen.findByRole<HTMLButtonElement>("button", {
      name: "Save group",
      hidden: true,
    });
    expect(save.disabled).toBe(true);
    fireEvent.click(screen.getByRole("radio", { name: /Album 2/, hidden: true }));
    fireEvent.click(save);
    await waitFor(() =>
      expect(server.of("PUT /library/editions")[0]?.body).toEqual({
        name: "Album 1",
        albumIds: [1, 2],
        preferredAlbumId: 2,
      }),
    );
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Merge back into the original" }));
    });
    await waitFor(() => expect(gone).toHaveBeenCalled());
  });
});
