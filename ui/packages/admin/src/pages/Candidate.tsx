/** An artist MusicBrainz knows, for someone to compare before choosing. */
import { Button, type ArtistReference } from "@tonearm/design";

const about = (a: ArtistReference) =>
  [
    a.disambiguation,
    a.type,
    a.beginArea ? [a.beginArea, a.country].filter(Boolean).join(", ") : (a.area ?? a.country),
    a.begin && (a.end ? `${a.begin}–${a.end}` : `since ${a.begin}`),
  ]
    .filter(Boolean)
    .join(" · ");

export function Candidate({
  artist: a,
  busy,
  action,
  onUse,
}: {
  artist: ArtistReference;
  busy: boolean;
  /** What the button does. */
  action?: string;
  onUse?: () => void;
}) {
  return (
    <li className="admin-person">
      <div>
        <p>{a.name}</p>
        {about(a) && <p className="ta-secondary">{about(a)}</p>}
        <a href={a.sourceUrl} target="_blank" rel="noreferrer">
          View {a.name} on MusicBrainz
        </a>
      </div>
      {onUse && (
        <Button
          size="sm"
          disabled={busy}
          aria-label={`${action}: ${[a.name, about(a)].filter(Boolean).join(", ")}`}
          onClick={onUse}
        >
          {action}
        </Button>
      )}
    </li>
  );
}
