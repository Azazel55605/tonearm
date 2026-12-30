/** Saved radio stations: the list under You → Discover, and saving, editing and deleting one. */
import { useEffect, useState } from "react";
import { Pencil, Play, QrCode, Trash2 } from "lucide-react";
import {
  Button,
  DEFAULT_DISCOVERY,
  Dialog,
  DiscoverySlider,
  IconButton,
  TextField,
  discoveryText,
} from "@tonearm/design";
import { errorText } from "./bridge";
import { useCardHost } from "./cardHost";
import {
  seedText,
  type makeRadioApi,
  type SavedStation,
  type Station,
  type StationSource,
} from "./radio";

type RadioApi = ReturnType<typeof makeRadioApi>;

const NAME_LIMIT = 200;

/** Save a new station, or rename and rebalance a saved one. */
export type StationEditing =
  | { kind: "save"; source: StationSource; name: string; discovery?: number }
  | { kind: "edit"; saved: SavedStation };

export function StationDialog({
  api,
  editing,
  onClose,
  onSaved,
}: {
  api: RadioApi;
  editing: StationEditing;
  onClose: () => void;
  onSaved: (saved: SavedStation) => void;
}) {
  const initial =
    editing.kind === "edit"
      ? { name: editing.saved.name, station: editing.saved.station }
      : {
          name: editing.name,
          station: { ...editing.source, discovery: editing.discovery ?? DEFAULT_DISCOVERY },
        };
  const [name, setName] = useState(initial.name);
  const [discovery, setDiscovery] = useState(initial.station.discovery);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const trimmed = name.trim();
  const invalid =
    trimmed.length === 0
      ? "Enter a name."
      : trimmed.length > NAME_LIMIT
        ? `Use at most ${NAME_LIMIT} characters.`
        : null;
  const save = async () => {
    if (invalid || busy) return;
    setBusy(true);
    setError(null);
    const station: Station = { ...initial.station, discovery };
    try {
      onSaved(
        editing.kind === "edit"
          ? await api.update(editing.saved.id, trimmed, station)
          : await api.create(trimmed, station),
      );
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={editing.kind === "edit" ? "Edit station" : "Save station"}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={busy || invalid !== null} onClick={() => void save()}>
            {editing.kind === "edit" ? "Save changes" : "Save station"}
          </Button>
        </>
      }
    >
      <form
        className="app-station-form"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <TextField
          label="Name"
          value={name}
          maxLength={NAME_LIMIT + 50}
          error={name && invalid}
          onChange={(e) => setName(e.target.value)}
        />
        <p className="ta-secondary">
          {seedText(initial.station.seed)}. Each play picks a new mix from what's in your library
          then.
        </p>
        {editing.kind === "edit" && !editing.saved.available && (
          <p className="app-error">Source unavailable. Delete the station or keep it for later.</p>
        )}
        <div>
          <span className="ta-label">Balance: {discoveryText(discovery).toLowerCase()}</span>
          <DiscoverySlider value={discovery} onCommit={setDiscovery} label="Station balance" />
        </div>
        {error && (
          <p className="app-error" role="alert">
            {error}
          </p>
        )}
      </form>
    </Dialog>
  );
}

/** You → Discover: this library's stations, played fresh each time. */
export function StationsSection({
  api,
  ready,
  blocked = false,
  cards = false,
  onPlay,
}: {
  /** These are server stations, which a music card can play. */
  cards?: boolean;
  /** Null while the server can't be reached. */
  api: RadioApi | null;
  /** The player can take commands. */
  ready: boolean;
  /** The connected synchronized group can't play radio. */
  blocked?: boolean | undefined;
  onPlay: (station: Station) => void;
}) {
  const [stations, setStations] = useState<SavedStation[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<SavedStation | null>(null);
  const [deleting, setDeleting] = useState<SavedStation | null>(null);
  const [busy, setBusy] = useState(false);
  const [tick, setTick] = useState(0);
  const refresh = () => setTick((t) => t + 1);
  const host = useCardHost();
  useEffect(() => {
    if (!api) return;
    let live = true;
    api.list().then(
      (list) => {
        if (!live) return;
        setStations(list);
        setError(null);
      },
      (e: unknown) => live && setError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, [api, tick]);

  // The definition may have changed since the list loaded, e.g. after a rescan.
  const play = async (s: SavedStation) => {
    if (!api) return;
    setBusy(true);
    try {
      const latest = await api.get(s.id);
      if (latest.available) onPlay(latest.station);
      else refresh();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const remove = async (s: SavedStation) => {
    if (!api) return;
    setBusy(true);
    try {
      await api.remove(s.id);
      setDeleting(null);
      refresh();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="app-stations" aria-labelledby="stations-title">
      <h2 id="stations-title" className="ta-title">
        Your stations
      </h2>
      {blocked && api && (
        <p className="ta-secondary">
          Synchronized groups can’t play stations. Disconnect from the group to play one here.
        </p>
      )}
      {!api ? (
        <p className="ta-secondary">Connect to the server to play and change your stations.</p>
      ) : error ? (
        <p className="app-error" role="alert">
          {error}
        </p>
      ) : stations?.length === 0 ? (
        <p className="ta-secondary">
          Choose Save station on a track, album, artist, folder or playlist. A station plays a new
          mix each time.
        </p>
      ) : (
        <ul className="app-stations__list">
          {(stations ?? []).map((s) => (
            <li key={s.id} className="app-stations__row">
              <IconButton
                label={`Play ${s.name}`}
                icon={<Play size={18} />}
                disabled={!ready || blocked || busy || !s.available}
                onClick={() => void play(s)}
              />
              <span className="app-stations__text">
                <span>{s.name}</span>
                <span className="ta-secondary">
                  {s.available
                    ? `${seedText(s.station.seed)} · ${discoveryText(s.station.discovery)}`
                    : "Source unavailable"}
                </span>
              </span>
              {cards && host && s.available && (
                <IconButton
                  label={`Make a music card for ${s.name}`}
                  icon={<QrCode size={16} />}
                  disabled={busy}
                  onClick={() => host.make({ type: "station", id: s.id }, s.name)}
                />
              )}
              <IconButton
                label={`Edit ${s.name}`}
                icon={<Pencil size={16} />}
                disabled={busy}
                onClick={() => setEditing(s)}
              />
              <IconButton
                label={`Delete ${s.name}`}
                icon={<Trash2 size={16} />}
                disabled={busy}
                onClick={() => setDeleting(s)}
              />
            </li>
          ))}
        </ul>
      )}
      {api && editing && (
        <StationDialog
          api={api}
          editing={{ kind: "edit", saved: editing }}
          onClose={() => setEditing(null)}
          onSaved={() => {
            setEditing(null);
            void refresh();
          }}
        />
      )}
      <Dialog
        open={deleting !== null}
        onClose={() => setDeleting(null)}
        title={deleting ? `Delete ${deleting.name}?` : "Delete station?"}
        actions={
          <>
            <Button onClick={() => setDeleting(null)}>Keep station</Button>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => deleting && void remove(deleting)}
            >
              Delete station
            </Button>
          </>
        }
      >
        <p>Music that's already queued keeps playing.</p>
      </Dialog>
    </section>
  );
}
