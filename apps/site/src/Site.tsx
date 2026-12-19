import { AmbientBackdrop } from "@tonearm/design";
import { useDemoPlayer } from "@tonearm/design/demo";
import { Opening } from "./sections/Opening";
import { BitPerfect } from "./sections/BitPerfect";
import { Apps } from "./sections/Apps";

export type DemoPlayer = ReturnType<typeof useDemoPlayer>;

/** The whole page. One simulated player drives every live component on it. */
export function Site() {
  const player = useDemoPlayer();
  return (
    <>
      <AmbientBackdrop src={player.track.artUrl} />
      <main className="site">
        <Opening player={player} />
        <BitPerfect />
        <Apps player={player} />
      </main>
    </>
  );
}
