import { AmbientBackdrop } from "@tonearm/design";
import { useDemoPlayer } from "@tonearm/design/demo";

/** The whole page. One simulated player drives every live component on it. */
export function Site() {
  const player = useDemoPlayer();
  return (
    <>
      <AmbientBackdrop src={player.track.artUrl} />
      <main className="site">
        <h1 className="ta-display">Tonearm</h1>
      </main>
    </>
  );
}
