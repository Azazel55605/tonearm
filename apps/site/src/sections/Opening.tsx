import { Artwork, Glass, SignalTrace, Transport } from "@tonearm/design";
import type { DemoPlayer } from "../pages/Home";
import { repo } from "../links";

export function Opening({ player }: { player: DemoPlayer }) {
  const { track } = player;
  return (
    <header className="site-opening">
      <div className="site-opening__text">
        <h1 className="ta-display" tabIndex={-1}>
          Tonearm
        </h1>
        <p className="site-opening__promise">A bit-perfect music player for your own library.</p>
        <p className="ta-secondary">
          Your files play exactly as they were recorded, on your computer, your phone and the
          speakers around your home, from a server you run yourself.
        </p>
        <div className="site-actions">
          <a className="ta-button" data-variant="primary" data-size="md" href="#get-it">
            Get Tonearm
          </a>
          <a className="ta-button" data-variant="glass" data-size="md" href={repo}>
            View on GitHub
          </a>
        </div>
      </div>
      <Glass
        level="regular"
        className="site-player"
        data-playing={player.playing || undefined}
        role="group"
        aria-label="A track playing in Tonearm"
      >
        <Artwork src={track.artUrl} seed={`${track.artist} — ${track.album}`} alt="" glow />
        <div className="site-player__info">
          <p className="ta-title">{track.title}</p>
          <p className="ta-secondary">
            {track.artist} · {track.album}
          </p>
          <SignalTrace path={player.signalPath} />
        </div>
        <Transport
          playing={player.playing}
          onPlayPause={player.onPlayPause}
          onPrevious={player.onPrevious}
          onNext={player.onNext}
        />
      </Glass>
    </header>
  );
}
