import { memo } from "react";
import { Glass, SignalPathPanel } from "@tonearm/design";
import { demoBitPerfectPath, demoModifiedPath } from "@tonearm/design/demo";

export const BitPerfect = memo(function BitPerfect() {
  return (
    <section id="bit-perfect" className="site-section" aria-labelledby="bit-perfect-title">
      <div className="site-section__intro">
        <h2 id="bit-perfect-title" className="ta-headline">
          Bit-perfect, and it shows
        </h2>
        <p className="ta-secondary">
          What reaches your speakers or DAC is exactly what is in the file. The Signal Path follows
          the music from the file to the output and says so plainly when something changes it, such
          as a volume setting or a device that needs another sample rate.
        </p>
      </div>
      <div className="site-paths">
        <figure className="site-path">
          <figcaption className="ta-label">Untouched</figcaption>
          <Glass level="regular" className="site-path__panel">
            <SignalPathPanel path={demoBitPerfectPath} hideLabel />
          </Glass>
        </figure>
        <figure className="site-path">
          <figcaption className="ta-label">Changed on the way</figcaption>
          <Glass level="regular" className="site-path__panel">
            <SignalPathPanel path={demoModifiedPath} hideLabel />
          </Glass>
        </figure>
      </div>
    </section>
  );
});
