import { AmbientBackdrop } from "@tonearm/design";
import { useDemoPlayer } from "@tonearm/design/demo";
import { Opening } from "../sections/Opening";
import { BitPerfect } from "../sections/BitPerfect";
import { Apps } from "../sections/Apps";
import { Receivers } from "../sections/Receivers";
import { More } from "../sections/More";
import { HowItFits } from "../sections/HowItFits";
import { GetIt } from "../sections/GetIt";

export type DemoPlayer = ReturnType<typeof useDemoPlayer>;

/** The long page. One simulated player drives every live component on it. */
export function Home() {
  const player = useDemoPlayer();
  return (
    <>
      <AmbientBackdrop src={player.track.artUrl} />
      <main className="site">
        <Opening player={player} />
        <BitPerfect />
        <Apps player={player} />
        <Receivers />
        <More />
        <HowItFits />
        <GetIt />
      </main>
    </>
  );
}
