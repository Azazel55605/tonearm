import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { HostView } from "./roomApi";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string) => p,
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

const { RoomScreen, QrCode } = await import("./Rooms");
const { inviteLinks } = await import("./roomApi");

/** jsdom has no showModal, so find a dialog by its title. */
async function dialogTitled(title: string) {
  return waitFor(() => {
    const found = [...document.querySelectorAll("dialog")].find(
      (d) => d.querySelector(".ta-dialog__header")?.textContent === title,
    );
    if (!found) throw new Error(`no dialog titled ${title}`);
    return found;
  });
}

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

const song = (id: number, title: string) => ({
  id,
  title,
  artist: "Lena Osk",
  album: "Quiet",
  durationMs: 200_000,
});
const leader = { target: { type: "connect" as const, player: "desk" }, name: "Desk", timed: true };
function host(patch: Partial<HostView> = {}): HostView {
  return {
    id: "room_1",
    name: "Kitchen",
    expiresAt: Date.now() + 3_600_000,
    serverMs: 1_000,
    playback: {
      state: "playing",
      current: song(1, "Harbour"),
      positionMs: 10_000,
      observedAt: 1_000,
    },
    queued: null,
    held: false,
    requests: [
      {
        id: 3,
        track: song(2, "Low Tide"),
        votes: 2,
        voted: false,
        mine: false,
        requestedBy: "Ana",
        queuing: false,
        guestId: 4,
      },
    ],
    leader,
    guests: [{ id: 4, name: "Ana" }],
    invitesEnabled: true,
    error: null,
    followers: [
      {
        output: { target: { type: "cast", device: 9 }, name: "Living room", timed: false },
        offsetMs: 150,
        driftMs: 20,
        measuredAt: Date.now(),
        state: "playing",
        error: null,
      },
    ],
    ...patch,
  };
}

function serve(view: HostView) {
  const sent: [string, string, unknown][] = [];
  invoke.mockImplementation(
    async (cmd: string, args: { method?: string; path?: string; body?: unknown }) => {
      if (cmd === "api_send") {
        sent.push([args.method ?? "", args.path ?? "", args.body]);
        if (args.method === "DELETE") return null;
        return view;
      }
      if (cmd === "server_status")
        return {
          url: "https://music.example",
          username: "u",
          role: "user",
          checkCertificate: true,
        };
      return null;
    },
  );
  return sent;
}

describe("Room", () => {
  it("shows the leader, winning request, guests and outputs", async () => {
    serve(host());
    render(<RoomScreen id="room_1" narrow={false} onBack={() => {}} />);
    await screen.findByRole("heading", { name: "Kitchen" });
    expect(screen.getByText("Leader · Desk")).toBeTruthy();
    expect(screen.getByText(/winning with 2 votes/)).toBeTruthy();
    expect(screen.getByText("Ana")).toBeTruthy();
    expect(screen.getAllByText(/Best effort/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/20 ms ahead/).length).toBeGreaterThan(0);
  });

  it("votes and dismisses with the documented bodies", async () => {
    const sent = serve(host());
    render(<RoomScreen id="room_1" narrow={false} onBack={() => {}} />);
    fireEvent.click(await screen.findByRole("button", { name: "Vote for Low Tide" }));
    await waitFor(() =>
      expect(sent).toContainEqual([
        "POST",
        "rooms/room_1",
        { type: "vote", requestId: 3, up: true },
      ]),
    );
    fireEvent.click(screen.getByRole("button", { name: "Dismiss Low Tide" }));
    await waitFor(() =>
      expect(sent).toContainEqual(["POST", "rooms/room_1", { type: "dismiss", requestId: 3 }]),
    );
  });

  it("asks before replacing the guest link and keeps the new one in memory", async () => {
    const sent = serve(host({ invite: "tai_x", invitePath: "listen#room=room_1&invite=tai_x" }));
    render(<RoomScreen id="room_1" narrow={false} onBack={() => {}} />);
    fireEvent.click(await screen.findByRole("button", { name: "Replace link" }));
    expect(sent.some(([, , b]) => (b as { type?: string })?.type === "invite")).toBe(false);
    const dialog = await dialogTitled("Replace the guest link?");
    fireEvent.click(dialog.querySelector("footer button:last-child") as HTMLElement);
    await waitFor(() =>
      expect(sent).toContainEqual(["POST", "rooms/room_1", { type: "invite", enabled: true }]),
    );
    await waitFor(() =>
      expect(inviteLinks.get("room_1")).toBe(
        "https://music.example/listen#room=room_1&invite=tai_x",
      ),
    );
  });

  it("ends the room and returns", async () => {
    const sent = serve(host());
    const onBack = vi.fn();
    render(<RoomScreen id="room_1" narrow={false} onBack={onBack} />);
    fireEvent.click(await screen.findByRole("button", { name: "End room" }));
    const dialog = await dialogTitled("End Kitchen?");
    fireEvent.click(dialog.querySelector("footer button:last-child") as HTMLElement);
    await waitFor(() => expect(onBack).toHaveBeenCalled());
    expect(sent).toContainEqual(["DELETE", "rooms/room_1", null]);
    expect(sent.some(([, , b]) => (b as { type?: string })?.type === "stop")).toBe(false);
  });
});

describe("QR code", () => {
  it("draws the link as a labelled image", () => {
    render(<QrCode text="https://music.example/listen#room=r&invite=i" label="Guest link" />);
    const img = screen.getByRole("img", { name: "Guest link" });
    expect(img.querySelector("path")?.getAttribute("d")?.length).toBeGreaterThan(100);
  });
});
