import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import { editionRows, type EditionAlbum, type EditionTrack } from "../types/editions";
import { EditionComparison } from "./Editions";

afterEach(cleanup);

const track = (id: number, title: string, matches: EditionTrack["matches"] = []): EditionTrack => ({
  id,
  disc: 1,
  number: id % 10,
  title,
  durationMs: 61_000,
  codec: "flac",
  lossless: true,
  sampleRate: 44_100,
  bitDepth: 16,
  channels: 2,
  bitrateKbps: null,
  loudnessLufs: null,
  truePeakDb: null,
  dynamicRangeDb: null,
  loudnessRangeLu: null,
  matches,
});
const album = (id: number, tracks: EditionTrack[]): EditionAlbum => ({
  id,
  title: `Album ${id}`,
  artist: "Lena Osk",
  year: 2000 + id,
  manual: false,
  artworkId: null,
  loudnessLufs: null,
  truePeakDb: null,
  tracks,
});

const pair = [
  album(1, [
    track(11, "Copper Wire", [
      { trackId: 21, kind: "possibleAlternateMaster" },
      { trackId: 22, kind: "exactFile" },
    ]),
    track(12, "Only here"),
  ]),
  album(2, [
    track(21, "Copper Wire (remaster)", [{ trackId: 11, kind: "possibleAlternateMaster" }]),
    track(22, "Copper Wire", [{ trackId: 11, kind: "exactFile" }]),
  ]),
];

describe("editions", () => {
  it("pairs the most certain match and shows every track once", () => {
    const ids = editionRows(pair).map((r) => r.map((c) => c?.track.id ?? null));
    expect(ids).toEqual([
      [11, 22],
      [12, null],
      [null, 21],
    ]);
  });

  it("names the preferred edition, the match and missing measurements", () => {
    render(<EditionComparison albums={pair} preferredId={2} artUrl={() => undefined} />);
    const [first, second] = screen.getAllByRole("columnheader");
    expect(within(first as HTMLElement).queryByText("Preferred")).toBeNull();
    expect(within(second as HTMLElement).getByText("Preferred")).toBeTruthy();
    expect(within(second as HTMLElement).getByText("Loudness not measured yet")).toBeTruthy();
    expect(screen.getByText("Same file")).toBeTruthy();
    expect(screen.getByText(/1 of 3 tracks are on both/)).toBeTruthy();
    expect(screen.getAllByText("No match")).toHaveLength(2);
  });
});
