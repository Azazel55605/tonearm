import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { integrations } from "./integrations";
import { providerApi, providerReady } from "./providers";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue({}),
  convertFileSrc: (path: string) => path,
  Channel: vi.fn(),
}));

it("keeps device listening consent and Discord on the installation", async () => {
  await integrations.listenBrainzSharing(true);
  await integrations.setDeviceListens("generation");
  await integrations.setDeviceListens(null);
  await integrations.setDiscord(false, "");
  expect(vi.mocked(invoke).mock.calls).toEqual([
    [
      "api_send",
      {
        method: "POST",
        path: "integrations",
        body: { type: "listenBrainzSharing", enabled: true },
      },
    ],
    ["device_listens_set", { generation: "generation" }],
    ["device_listens_set", { generation: null }],
    ["discord_set", { enabled: false, applicationId: "" }],
  ]);
});

it("uses the provider catalogue for personal podcast episodes", async () => {
  expect(
    providerReady({
      provider: "podcasts",
      enabled: true,
      configured: true,
      access: "playback",
      linked: false,
      username: null,
      quality: null,
      collections: ["subscriptions"],
      capabilities: ["queue", "artwork", "subscriptions"],
    }),
  ).toBe(true);
  await providerApi.browse("podcasts", "album", "show", "50");
  expect(invoke).toHaveBeenLastCalledWith("api_get", {
    path: "providers/podcasts/browse?kind=album&id=show&cursor=50",
  });
});
