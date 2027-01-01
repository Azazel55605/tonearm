import { Visualizer, generatedCover } from "@tonearm/design";
import { engineVisualizer, type Track } from "../bridge";
import { tvTrackArt } from "./library";
import { useTvProgress } from "./player";

/** The visualizer with a clock for the record. Apart from the page, which needn't follow it. */
export function TvVisualizer({ track, playing }: { track: Track; playing: boolean }) {
  const { positionMs } = useTvProgress();
  return (
    <Visualizer
      source={engineVisualizer ?? null}
      pickers="menu"
      fps={30}
      active
      lowPower
      clock={{ positionMs, durationMs: track.provider?.live ? 0 : track.durationMs, playing }}
      cover={
        tvTrackArt(track, "cover") ?? generatedCover(`${track.artist.name} — ${track.album.name}`)
      }
    />
  );
}
