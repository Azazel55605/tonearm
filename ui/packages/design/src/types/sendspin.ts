/** A saved speaker or browser. Use groupId as the Connect transport target. */
export interface SendspinPlayer {
  id: string;
  name: string;
  kind: "browser" | "sendspin";
  groupId: string;
  groupName: string;
  online: boolean;
  fallback: boolean;
  volume: number;
  muted: boolean;
  delayMs: number;
}

export interface SendspinDirectory {
  serverId: string;
  players: SendspinPlayer[];
  pending: { clientId: string; name: string }[];
}

export type SendspinAction =
  | { type: "approve"; clientId: string; name: string }
  | { type: "rename"; id: string; name: string }
  | ({ type: "level" } & Pick<SendspinPlayer, "id" | "volume" | "muted" | "delayMs">)
  | { type: "join"; id: string; groupId: string }
  | { type: "separate"; id: string }
  | { type: "renameGroup"; groupId: string; name: string }
  | { type: "forget"; id: string };

export interface KioskCode {
  code: string;
  /** Lifetime in seconds. A new code invalidates this one. */
  expiresIn: number;
}
