/** Library health, folder settings, moves and backups, as the server describes them. */
import type { EditionAlbum, EditionIndex } from "@tonearm/design";

export type Severity = "error" | "warning" | "info";

export interface Finding {
  /** Opaque; passed back unchanged to dismiss this evidence. Group examples have none. */
  id?: string;
  kind: string;
  severity: Severity;
  uncertain: boolean;
  rootId: number;
  folder: string;
  path: string;
  relatedPath: string | null;
  trackId: number | null;
  albumId: number | null;
  album: string | null;
  evidence: string;
  scannedAt: number | null;
}

/** Narrows the report. The server sends these with each group, ready to merge. */
export interface HealthFilter {
  root?: number;
  path?: string;
  exactFolder?: boolean;
  album?: number;
  severity?: string;
  kind?: string;
}
export interface HealthQuery extends HealthFilter {
  groupBy: "none" | "severity" | "folder" | "album";
  search?: string;
  dismissed?: boolean;
  offset?: number;
  limit?: number;
}
export interface FindingGroup {
  filter: HealthFilter;
  count: number;
  example: Finding;
}
export interface HealthReport {
  items: (Finding | FindingGroup)[];
  /** Groups or rows. */
  total: number;
  findings: number;
  lastScanAt: number | null;
}

export interface FolderSettings {
  rootId: number;
  path: string;
  description: string;
  artworkId: number | null;
  playOrder: "album" | "filename";
  recursive: boolean;
  shuffle: boolean;
  excludedFromDiscovery: boolean;
}

export interface RootStatus {
  rootId: number;
  path: string;
  checkedAt: number | null;
  issue: string | null;
}
export interface FolderChange {
  id: number;
  rootId: number;
  path: string;
  previous: string | null;
  kind: "added" | "updated" | "removed" | "moved";
  at: number;
}

export interface PendingMove {
  id: string;
  fromRoot: number;
  fromPath: string;
  toRoot: number;
  toPath: string;
  digest: string;
  ambiguous: boolean;
  /** Where each cut of a CUE sheet starts, in milliseconds. */
  offsets: number[];
}

export interface BackupSchedule {
  enabled: boolean;
  intervalHours: number;
  retain: number;
}
export interface BackupStatus {
  directory: string;
  directoryError: string | null;
  running: boolean;
  schedule: BackupSchedule & {
    lastAttempt: number | null;
    lastSuccess: number | null;
    lastError: string | null;
  };
  /** 0 means within the next minute. */
  nextAt: number | null;
  snapshots: { id: string; createdAt: number; bytes: number }[];
}
export interface BackupPreview {
  id: string;
  createdAt: number;
  sha256: string;
  counts: Record<string, number>;
  mounts: { path: string; available: boolean }[];
  replaces: string[];
  includes: string[];
  excludes: string[];
  reentry: string[];
}

export interface EditionGroupInput {
  id?: number;
  name: string;
  albumIds: number[];
  preferredAlbumId: number;
}

type Request = <T>(method: string, path: string, body?: unknown) => Promise<T>;

const query = (values: object) =>
  new URLSearchParams(
    Object.entries(values).flatMap(([k, v]) =>
      v === undefined || v === "" ? [] : [[k, String(v)]],
    ),
  ).toString();

export function managementApi(request: Request) {
  return {
    health: (q: HealthQuery) => request<HealthReport>("GET", `/library/health?${query(q)}`),
    dismissFinding: (id: string, dismissed: boolean) =>
      request<undefined>("PUT", "/library/health/dismiss", { id, dismissed }),
    saveFolder: (settings: FolderSettings) =>
      request<FolderSettings>("PUT", "/library/folders/settings", settings),
    folderActivity: (q: { root?: number; path?: string; before?: number; limit?: number } = {}) =>
      request<{ roots: RootStatus[]; changes: FolderChange[] }>(
        "GET",
        `/library/folders/activity?${query(q)}`,
      ),
    moves: () => request<{ moves: PendingMove[] }>("GET", "/library/moves"),
    decideMoves: (action: "relink" | "separate", ids: string[]) =>
      request<{ scanId: number; reviewed: number }>("POST", "/library/moves", { action, ids }),
    backups: () => request<BackupStatus>("GET", "/library/backups"),
    saveBackups: (schedule: BackupSchedule) =>
      request<undefined>("PUT", "/library/backups", schedule),
    createBackup: () => request<undefined>("POST", "/library/backups"),
    previewBackup: (id: string) =>
      request<BackupPreview>("GET", `/library/backups/${encodeURIComponent(id)}/preview`),
    editions: (q: { album?: number; offset?: number; limit?: number } = {}) =>
      request<EditionIndex>("GET", `/library/editions?${query(q)}`),
    compareEditions: (albumIds: number[]) =>
      request<{ albums: EditionAlbum[] }>("POST", "/library/editions/compare", { albumIds }),
    saveEditions: (group: EditionGroupInput) =>
      request<{ id: number }>("PUT", "/library/editions", group),
    deleteEditions: (id: number) => request<undefined>("DELETE", `/library/editions/${id}`),
    splitAlbum: (albumId: number, trackIds: number[]) =>
      request<{ albumId: number }>("POST", "/library/editions/split", { albumId, trackIds }),
    undoSplit: (id: number) => request<undefined>("DELETE", `/library/editions/split/${id}`),
  };
}
