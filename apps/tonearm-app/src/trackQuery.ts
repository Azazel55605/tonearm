/** Filters for the track search, and the query they make. */
import type { Label } from "./personal";

export const TEXT_FILTERS = [
  { field: "title", label: "Title" },
  { field: "artist", label: "Artist" },
  { field: "albumArtist", label: "Album artist" },
  { field: "album", label: "Album" },
  { field: "composer", label: "Composer" },
  { field: "genre", label: "Genre" },
  { field: "codec", label: "Codec" },
  { field: "path", label: "File or folder" },
  { field: "lyrics", label: "Lyrics" },
] as const;

export type TextFilter = (typeof TEXT_FILTERS)[number]["field"];

export interface TrackFilters {
  text: Partial<Record<TextFilter, string>>;
  /** Four digits each, or empty. Only one of them means that year alone. */
  from: string;
  to: string;
  tag: Label | null;
}

export const noFilters: TrackFilters = { text: {}, from: "", to: "", tag: null };

const clean = (s: string) => s.replaceAll('"', "").trim();
const quoted = (s: string) => (/\s/.test(s) ? `"${s}"` : s);

/** One chip per filter in use, with the filters left once it's removed. */
export function filterChips(f: TrackFilters) {
  const chips: { key: string; label: string; without: TrackFilters }[] = [];
  for (const { field, label } of TEXT_FILTERS) {
    const value = clean(f.text[field] ?? "");
    if (!value) continue;
    chips.push({
      key: field,
      label: `${label}: ${value}`,
      without: { ...f, text: { ...f.text, [field]: "" } },
    });
  }
  const years = [clean(f.from), clean(f.to)].filter(Boolean);
  if (years.length)
    chips.push({
      key: "year",
      label: `Year: ${[...new Set(years)].join("–")}`,
      without: { ...f, from: "", to: "" },
    });
  if (f.tag) chips.push({ key: "tag", label: `Tag: ${f.tag.name}`, without: { ...f, tag: null } });
  return chips;
}

export const hasFilters = (f: TrackFilters) => filterChips(f).length > 0;

/** What was typed, tidied so a half-typed phrase or field doesn't read as a mistake. */
function typed(text: string) {
  let t = text.trim();
  if ((t.match(/"/g)?.length ?? 0) % 2) t += '"';
  return t
    .replace(/(^|\s)[^\s":]+:(?:"\s*")?$/, "")
    .replace(/(^|\s)"\s*"/g, "")
    .trim();
}

export function trackQuery(text: string, f: TrackFilters): string {
  const parts = [typed(text)];
  for (const { field } of TEXT_FILTERS) {
    const value = clean(f.text[field] ?? "");
    if (value) parts.push(`${field}:${quoted(value)}`);
  }
  const years = [clean(f.from), clean(f.to)].filter(Boolean);
  if (years.length) parts.push(`year:${years.join("-")}`);
  // The ID keeps working when the tag is renamed.
  if (f.tag) parts.push(`tagId:${f.tag.id}`);
  return parts.filter(Boolean).join(" ");
}

export const yearProblem = (year: string) =>
  !year.trim() || /^[12]\d{3}$/.test(year.trim()) ? null : "Enter a year such as 1975.";
