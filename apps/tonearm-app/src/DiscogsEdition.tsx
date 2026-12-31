/** The Discogs edition an admin matched to a server album. Read each time, never stored. */
import { useEffect, useState } from "react";
import { Button, DiscogsAttribution, DiscogsDetails, discogsSummary } from "@tonearm/design";
import type { DiscogsRelease } from "@tonearm/design";
import { integrations } from "./integrations";
import { useOpenLink } from "./links";

/** Give it the album as its key. Nothing shows without a match, or while Discogs can't answer. */
export function DiscogsEdition({ albumId }: { albumId: number }) {
  const [release, setRelease] = useState<DiscogsRelease | null>(null);
  const [open, setOpen] = useState(false);
  const openLink = useOpenLink();
  useEffect(() => {
    let live = true;
    integrations.discogsRelease(albumId).then(
      (r) => live && setRelease(r?.release ?? null),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [albumId]);
  if (!release) return null;
  return (
    <section className="app-section app-discogs" aria-labelledby="discogs-title">
      <h2 id="discogs-title" className="ta-title">
        Edition
      </h2>
      <p>
        {release.title}
        <br />
        <span className="ta-secondary">{discogsSummary(release)}</span>
      </p>
      <Button size="sm" aria-expanded={open} onClick={() => setOpen(!open)}>
        {open ? "Hide edition details" : "Show track list and credits"}
      </Button>
      {open ? (
        <DiscogsDetails release={release} onOpen={openLink} />
      ) : (
        <DiscogsAttribution url={release.url} onOpen={openLink} />
      )}
    </section>
  );
}
