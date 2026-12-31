import type { SendspinDirectory, SendspinAction, KioskCode } from "@tonearm/design";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { server } from "./bridge";
import type { ConnectTarget } from "./connectBridge";

export interface ReceiverStatus {
  enabled: boolean;
  name: string;
  clientId: string | null;
  connected: boolean;
  playing: boolean;
  groupId: string | null;
  group: string | null;
  title: string | null;
  artist: string | null;
  volume: number;
  output: string | null;
  error: string | null;
}

/** Native Connect IDs have 43 characters and can also start with "spin-". */
export function isSendspinGroup(id: string) {
  return id.length === 48 && id.startsWith("spin-");
}

// These 43-character IDs end with a dash, which a native player's
// base64url-encoded 32-byte identifier cannot do.
export function isBrowserPlayer(id: string) {
  return id.length === 43 && id.startsWith("web-") && id.endsWith("-");
}
export function hasConnectVolume(id: string) {
  return isSendspinGroup(id) || isBrowserPlayer(id);
}

export const sendspin = {
  list: () => server.get<SendspinDirectory>("sendspin"),
  code: () => server.send<KioskCode>("POST", "sendspin", { type: "code" }),
  change: (action: SendspinAction) =>
    server.send<Record<string, never>>("POST", "sendspin", action),
  receiver: () => invoke<ReceiverStatus>("sendspin_get"),
  configure: (enabled: boolean, name: string) =>
    invoke<ReceiverStatus>("sendspin_configure", { enabled, name }),
  onChange: (cb: (status: ReceiverStatus) => void) =>
    listen<ReceiverStatus>("sendspin", (event) => cb(event.payload)),
  target: (groupId: string, name: string): ConnectTarget => ({
    kind: "connect",
    id: groupId,
    device: { id: groupId, name },
  }),
};
