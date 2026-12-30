/** Read-only album and credit browsing. Native code owns authentication, SAF and offline files. */
import { invoke } from "@tauri-apps/api/core";
import type { PersonDetails } from "@tonearm/design";
import { server, type Track } from "./bridge";

const formats = ["image/jpeg", "image/png", "image/webp", "text/plain", "application/pdf"] as const;

export interface AlbumMaterial {
  id: string;
  kind: "back" | "disc" | "booklet" | "scan" | "notes" | "pdf";
  label: string;
  mime: (typeof formats)[number];
  bytes: number | null;
  source: "file" | "embedded" | "coverArtArchive";
  sourceUrl: string | null;
}

export interface AlbumMaterials {
  albumId: number;
  items: AlbumMaterial[];
  releaseId: string | null;
  archiveStatus:
    | "local"
    | "offline"
    | "pending"
    | "disabled"
    | "unmatched"
    | "missing"
    | "unavailable"
    | "stale"
    | "available";
}

export interface PersonRecordings extends PersonDetails {
  items: Track[];
  limit: number;
  offset: number;
  total: number;
  offline?: boolean;
}

/** Start locally. When pending, repeat with archive=true to get the full replacement list. */
export function albumMaterials(albumId: number, archive = false): Promise<AlbumMaterials> {
  const path = `albums/${albumId}/materials`;
  return albumId < 0
    ? invoke("local_get", { path })
    : server.get(archive ? path + "?archive=true" : path);
}

/** Load one page at a time. Revoke any object URL on page changes and on unmount. */
export async function albumMaterial(albumId: number, item: AlbumMaterial): Promise<Blob> {
  if (!formats.includes(item.mime)) throw new Error("Unsupported album material.");
  const data = await invoke<ArrayBuffer | number[]>("album_material", { albumId, id: item.id });
  return new Blob([Array.isArray(data) ? new Uint8Array(data) : data], { type: item.mime });
}

/** Person IDs have no sign. Always keep the source of the originating track. */
export function personRecordings(
  source: "server" | "device",
  personId: string,
  offset = 0,
  limit = 100,
): Promise<PersonRecordings> {
  const path = `people/${encodeURIComponent(personId)}?offset=${offset}&limit=${limit}`;
  return source === "device" ? invoke("local_get", { path }) : server.get(path);
}
