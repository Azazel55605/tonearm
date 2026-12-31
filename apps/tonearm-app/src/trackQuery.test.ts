import { describe, expect, it } from "vitest";
import { filterChips, noFilters, trackQuery, yearProblem, type TrackFilters } from "./trackQuery";
import { compareVersion, diffText, fileOf, nameOf } from "./playlistVersions";
import { mergeGroups } from "./NewMusic";
import type { PlaylistEntry } from "./playlists";

const tag = { id: "a".repeat(32), name: "Late night" };
const all: TrackFilters = {
  text: { artist: "Lena Osk", codec: "flac", title: '  "' },
  from: "1970",
  to: "1979",
  tag,
};

describe("track search", () => {
  it("quotes values with spaces and searches tags by ID", () => {
    expect(trackQuery("wire", all)).toBe(
      `wire artist:"Lena Osk" codec:flac year:1970-1979 tagId:${tag.id}`,
    );
    expect(trackQuery("", { ...noFilters, from: "1975" })).toBe("year:1975");
  });

  it("treats half-typed phrases and fields as unfinished, not wrong", () => {
    expect(trackQuery('blue "slow sig', noFilters)).toBe('blue "slow sig"');
    expect(trackQuery("blue artist:", noFilters)).toBe("blue");
    expect(trackQuery('"', noFilters)).toBe("");
  });

  it("makes one chip per filter, each removable by itself", () => {
    const chips = filterChips(all);
    expect(chips.map((c) => c.label)).toEqual([
      "Artist: Lena Osk",
      "Codec: flac",
      "Year: 1970–1979",
      "Tag: Late night",
    ]);
    const without = chips.find((c) => c.key === "year")?.without;
    expect(without && trackQuery("", without)).not.toContain("year");
  });

  it("asks for four-digit years", () => {
    expect(yearProblem("75")).not.toBeNull();
    expect(yearProblem("1975")).toBeNull();
    expect(yearProblem("")).toBeNull();
  });
});

describe("playlist versions", () => {
  const now = ["a", "b", "c"].map(
    (entryId) => ({ entryId, trackId: 1, track: null }) as unknown as PlaylistEntry,
  );
  const saved = (ids: string[]) =>
    ids.map((entryId) => ({ entryId, trackId: 1, title: null, artist: null }));

  it("compares by entry, so the same track twice stays two entries", () => {
    const diff = compareVersion(now, saved(["c", "a", "d"]));
    expect([...diff.added]).toEqual(["d"]);
    expect(diff.removed.map((e) => e.entryId)).toEqual(["b"]);
    expect(diff.reordered).toBe(true);
    expect(diffText(diff)).toBe(
      "Restoring brings back 1 track, removes 1 track and changes the order.",
    );
  });

  it("says when nothing would change", () => {
    expect(diffText(compareVersion(now, saved(["a", "b", "c"])))).toBe(
      "The same as the playlist now.",
    );
  });

  it("reads names from paths of any system", () => {
    expect(fileOf("D:\\Music\\Album\\01 Tide.flac")).toBe("01 Tide.flac");
    expect(nameOf("Road trip.M3U8")).toBe("Road trip");
  });
});

it("shows a group once when a running scan makes it grow", () => {
  const group = (first: number, last: number) => ({
    first,
    last,
    trackCount: last - first,
    unread: 0,
    addedAt: 1,
  });
  expect(mergeGroups([group(1, 5), group(6, 8)], [group(6, 9)])).toEqual([
    group(6, 9),
    group(1, 5),
  ]);
});
