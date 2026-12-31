/** Phase 26 bridges. See docs/integrations.md for privacy and lifecycle rules. */
import { invoke } from "@tauri-apps/api/core";
import { musicIntegrations } from "@tonearm/design";
import { server, type Track } from "./bridge";

export interface DeviceListens {
  generation: string | null;
  pending: number;
}

export interface DiscordPresence {
  enabled: boolean;
  applicationId: string;
  defaultApplicationId: string;
  status:
    "disabled" | "waiting" | "connecting" | "connected" | "active" | "unavailable" | "rejected";
}

export const integrations = {
  ...musicIntegrations<Track>((body) => server.send("POST", "integrations", body)),
  deviceListens: () => invoke<DeviceListens>("device_listens_get"),
  /** Enable with the current account's sharing generation, disable with null. */
  setDeviceListens: (generation: string | null) =>
    invoke<DeviceListens>("device_listens_set", { generation }),
  /** Desktop only. Does not require a server connection. */
  discord: () => invoke<DiscordPresence>("discord_get"),
  setDiscord: (enabled: boolean, applicationId: string) =>
    invoke<DiscordPresence>("discord_set", { enabled, applicationId }),
};
