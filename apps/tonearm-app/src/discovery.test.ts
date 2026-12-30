import { it, expect, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { makeListeningApi } from "./listening";
import { makeBroadcastApi, tuner, type BroadcastDraft } from "./broadcasts";
import type { Track } from "./bridge";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

it("keeps recipe sources, replacement pins and the saved playlist in the chosen library", async () => {
  const send = vi.fn();
  const api = makeListeningApi(send).discovery;
  const recipe = { sources: [{ kind: "artist" as const, id: -4 }], curve: "peak" as const };
  const draw = { recipe, seed: 12, trackIds: [-7, -3], replaceId: -7 };
  await api.picks();
  await api.preview(draw);
  await api.create("Gym", recipe);
  await api.list();
  await api.get("key");
  await api.update("key", "Test", recipe);
  await api.savePlaylist("Order", {
    entries: [-5, -3].map((id) => ({ track: { id } as Track, profile: null, reasons: [] })),
  });
  await api.remove("key");
  expect(send.mock.calls).toEqual([
    ["POST", "discovery/picks", {}],
    ["POST", "discovery/preview", draw],
    ["POST", "discovery/recipes", { name: "Gym", recipe }],
    ["GET", "discovery/recipes"],
    ["GET", "discovery/recipes/key"],
    ["PUT", "discovery/recipes/key", { name: "Test", recipe }],
    ["POST", "playlists", { name: "Order", description: "", trackIds: [-5, -3] }],
    ["DELETE", "discovery/recipes/key"],
  ]);
});

it("publishes only editable fields and sends the expected revision and explicit access changes", async () => {
  const send = vi.fn();
  const api = makeBroadcastApi(send);
  const draft: BroadcastDraft = {
    name: "Night",
    timeZone: "Europe/Vienna",
    programmes: [
      { name: "Late", days: [6, 7], minute: 22 * 60, source: { kind: "mix", id: "night" } },
    ],
  };
  const readBack = { ...draft, owner: true, members: [], unavailable: 0 };
  await api.create(draft);
  await api.update("s", 4, readBack, true);
  await api.invite("s", "guest");
  await api.live("s");
  await api.request("s", 6);
  await api.revoke("s", 2);
  await api.remove("s");
  expect(send.mock.calls).toEqual([
    ["POST", "broadcasts", { ...draft, artworkId: null, requests: false }],
    [
      "PUT",
      "broadcasts/s",
      { ...draft, artworkId: null, requests: false, revision: 4, refresh: true },
    ],
    ["PUT", "broadcasts/s/members", { username: "guest" }],
    ["GET", "broadcasts/s/live"],
    ["POST", "broadcasts/s/requests", { trackId: 6 }],
    ["DELETE", "broadcasts/s/members/2"],
    ["DELETE", "broadcasts/s"],
  ]);
  await tuner.join("s");
  await tuner.get();
  await tuner.leave();
  expect(invoke).toHaveBeenCalledWith("broadcast_join", { id: "s" });
  expect(invoke).toHaveBeenCalledWith("broadcast_get");
  expect(invoke).toHaveBeenCalledWith("broadcast_leave");
});
