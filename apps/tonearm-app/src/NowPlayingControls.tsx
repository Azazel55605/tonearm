/** The occasional Now Playing controls, hidden until someone turns them on in Settings. */
import { Checkbox, Glass, setAuroraEnabled, useAuroraEnabled } from "@tonearm/design";

export interface NowPlayingExtras {
  /** Set A, Set B and the markers on the waveform. */
  loop: boolean;
  /** Mark a glitch for the timeline in Diagnostics. */
  glitch: boolean;
}

export const NO_EXTRAS: NowPlayingExtras = { loop: false, glitch: false };

export function NowPlayingControls({
  value,
  desktop,
  onChange,
}: {
  value: NowPlayingExtras;
  /** Computers can try the experiments. */
  desktop: boolean;
  onChange: (next: NowPlayingExtras) => void;
}) {
  const aurora = useAuroraEnabled();
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="now-playing-controls">
      <h2 id="now-playing-controls" className="ta-title">
        Now Playing controls
      </h2>
      <Checkbox
        label="Show A–B loop"
        hint="Set A and Set B repeat a passage of a track this device plays. Turning this off clears the loop."
        checked={value.loop}
        onChange={(e) => onChange({ ...value, loop: e.target.checked })}
      />
      <Checkbox
        label="Show Mark a glitch"
        hint="Marks the moment you hear a glitch in the playback timeline. Diagnostics always has this button."
        checked={value.glitch}
        onChange={(e) => onChange({ ...value, glitch: e.target.checked })}
      />
      {desktop && (
        <Checkbox
          label="Try the Aurora visualizer"
          hint="An experiment: adds Aurora to the visualizer styles. It draws with the graphics card and uses more power."
          checked={aurora}
          onChange={(e) => setAuroraEnabled(e.target.checked)}
        />
      )}
    </Glass>
  );
}
