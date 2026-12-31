import type { SignalPath, TrackDetailsData } from "@tonearm/design";
import type { Album, PlaylistSummary, Remote, Track } from "../client";

export function count(n: number, one: string, many = one + "s") {
  return `${n.toLocaleString("en")} ${n === 1 ? one : many}`;
}
export function length(ms: number) {
  const minutes = Math.round(ms / 60000);
  if (minutes < 1) return "under a minute";
  if (minutes < 60) return `${minutes} min`;
  const rest = minutes % 60;
  return `${Math.floor(minutes / 60)} h${rest ? ` ${rest} min` : ""}`;
}
export function formatBadge(f: Album["format"] | Track["format"]) {
  if (!f) return undefined;
  if (f.bitDepth && f.sampleRate) return `${f.bitDepth}/${Math.round(f.sampleRate / 100) / 10}`;
  return f.codec.toUpperCase();
}
export const canEdit = (p: PlaylistSummary) => p.role !== "viewer";
export function sharedText(p: PlaylistSummary) {
  if (p.role !== "owner") return `Shared by ${p.ownerName}`;
  return p.memberCount > 0 ? `Shared with ${count(p.memberCount, "person", "people")}` : "";
}

export function trackDetails(t: Track | null | undefined): TrackDetailsData {
  return {
    title: t?.title ?? "",
    artist: t?.artist.name ?? "",
    album: t?.album.name || "—",
    albumArtist: t?.albumArtist.name,
    year: t?.year ?? undefined,
    genre: t?.genre ?? undefined,
    trackNumber: t?.trackNumber ?? undefined,
    discNumber: t?.discNumber ?? undefined,
    credits: t?.composer ? [{ role: "Composer", names: [t.composer] }] : [],
    file: {
      path: t ? [t.folder.rootName, t.folder.path, t.fileName].filter(Boolean).join("/") : "—",
      codec: t?.format.codec ?? "—",
      container: t?.fileName.match(/\.(\w+)$/)?.[1]?.toUpperCase() ?? "—",
      sizeBytes: t?.fileSize ?? 0,
      bitrateKbps: t?.format.bitrateKbps ?? 0,
      sampleRate: t?.format.sampleRate ?? 0,
      bitDepth: t?.format.bitDepth ?? 0,
      channels: t?.format.channels ?? 0,
    },
  };
}

export const NO_PATH: SignalPath = { stages: [] };
/** For an output that says nothing about its path: named, and nothing claimed. */
export function unknownPath(output: string): SignalPath {
  return {
    stages: [
      {
        kind: "output",
        status: "unknown",
        summary: output,
        input: null,
        output: null,
        properties: [],
        notes: ["This output doesn't report its signal path, so nothing about it is confirmed."],
      },
    ],
  };
}

// Same rules as the server: only speaker groups and browser tabs take a level from elsewhere.
export const isSpeakerGroup = (id: string) => id.length === 48 && id.startsWith("spin-");
export const isBrowserTab = (id: string) =>
  id.length === 43 && id.startsWith("web-") && id.endsWith("-");
export const setsVolume = (target: Remote) =>
  target.kind === "receiver" || isSpeakerGroup(target.id) || isBrowserTab(target.id);
