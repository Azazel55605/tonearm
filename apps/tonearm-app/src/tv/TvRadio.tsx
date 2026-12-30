import { Radio as RadioIcon } from "lucide-react";
import { discoveryText } from "@tonearm/design";
import { errorText } from "../bridge";
import type { PlaylistScope } from "../playlists";
import { defaultDiscovery, radio, type StationSource } from "../radio";
import { tunerStore } from "../tunerStore";
import { useTv } from "./context";
import type { TvCollection } from "./library";

/** Radio from an album, artist, folder or playlist. Mixes and favourites just play. */
export function tvStation(collection: TvCollection, library: PlaylistScope): StationSource | null {
  switch (collection.kind) {
    case "album":
    case "artist":
      return { library, seed: { kind: collection.kind, id: collection.id } };
    case "playlist":
      return { library, seed: { kind: "playlist", id: collection.id } };
    case "folder":
      return collection.rootId === undefined
        ? null
        : {
            library,
            seed: { kind: "folder", rootId: collection.rootId, path: collection.path ?? "" },
          };
    default:
      return null;
  }
}

/** Starts a station on this TV at the listener's usual balance. */
export function startTvRadio(source: StationSource) {
  tunerStore.forget();
  return defaultDiscovery().then((discovery) => radio.start({ ...source, discovery }));
}

/** Steps the remote can choose; the nearest one shows as chosen. */
const balances = [
  { value: 20, label: "Familiar" },
  { value: 50, label: "Balanced" },
  { value: 80, label: "Discovery" },
];

/** Continue with similar music, or the balance and Stop of the radio that's playing. */
export function TvRadioControls() {
  const { playback, say } = useTv();
  const status = playback?.radio ?? null;
  const run = (action: Promise<unknown>, done: string) =>
    void action.then(
      () => say(done),
      (e: unknown) => say(errorText(e)),
    );
  if (!playback) return null;
  if (!status) {
    return (
      <button
        type="button"
        className="tv-pill"
        onClick={() =>
          run(defaultDiscovery().then(radio.continue), "Continuing with similar music")
        }
      >
        <RadioIcon aria-hidden="true" size={20} />
        Continue with similar music
      </button>
    );
  }
  const nearest = balances.reduce((a, b) =>
    Math.abs(b.value - status.discovery) < Math.abs(a.value - status.discovery) ? b : a,
  );
  const note = status.error
    ? `Couldn’t add more music: ${status.error}`
    : status.pending
      ? "Finding more music…"
      : status.exhausted
        ? "Nothing new to add for now."
        : `Radio: ${discoveryText(status.discovery).toLowerCase()}`;
  return (
    <div className="tv-radio" role="group" aria-label="Radio">
      <p className="tv-hint" role="status">
        {note}
      </p>
      <div className="tv-chips">
        {balances.map((b) => (
          <button
            key={b.value}
            type="button"
            className="tv-pill"
            aria-pressed={b === nearest}
            onClick={() => run(radio.continue(b.value), `Radio: ${b.label.toLowerCase()}`)}
          >
            {b.label}
          </button>
        ))}
        {status.error && (
          <button
            type="button"
            className="tv-pill"
            onClick={() => run(radio.continue(status.discovery), "Trying again")}
          >
            Try again
          </button>
        )}
        <button
          type="button"
          className="tv-pill"
          onClick={() => run(radio.stop(), "Radio stops after what's queued")}
        >
          Stop radio
        </button>
      </div>
    </div>
  );
}
