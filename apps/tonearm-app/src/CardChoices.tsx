/** Choices for music cards: rows with one selected, outputs, and what a card plays. */
import { useEffect, useId, useState, type ReactNode } from "react";
import { Artwork, Button, Segmented, TextField } from "@tonearm/design";
import { artUrl, errorText, library, type Album } from "./bridge";
import { useListeningApi } from "./listening";
import type { CardOutput, CardSelection } from "./musicCards";
import { useSearch } from "./MusicPicker";
import { canManage, playlistCount, usePlaylists } from "./playlists";
import type { SavedStation } from "./radio";
import { describeScene, useScenes } from "./sceneStore";

export interface Choice {
  value: string;
  label: string;
  hint?: string | undefined;
  disabled?: boolean | undefined;
}

/** A radio group with a line of explanation for each choice. */
export function ChoiceList({
  label,
  options,
  value,
  onChange,
  disabled = false,
}: {
  label: string;
  options: Choice[];
  value: string | null;
  onChange: (value: string) => void;
  disabled?: boolean;
}) {
  const name = useId();
  return (
    <fieldset className="app-choices" disabled={disabled}>
      <legend className="ta-label">{label}</legend>
      {options.map((o) => (
        <label key={o.value} className="app-choices__row">
          <input
            type="radio"
            name={name}
            checked={o.value === value}
            disabled={o.disabled}
            onChange={() => onChange(o.value)}
          />
          <span className="app-choices__text">
            <span>{o.label}</span>
            {o.hint && <span className="ta-secondary">{o.hint}</span>}
          </span>
        </label>
      ))}
    </fieldset>
  );
}

const statusText: Record<NonNullable<CardOutput["status"]>, string | undefined> = {
  available: undefined,
  offline: "Offline",
  unknown: "Not reachable yet",
  busy: "Used by another app",
  playing: "Playing now",
};
const kinds: Record<CardOutput["kind"], string> = {
  group: "Synchronized group",
  cast: "Receiver",
  connect: "Tonearm player",
};

export const outputKey = ({ output }: Pick<CardOutput, "output">) =>
  output.type === "connect" ? "connect:" + output.player : "cast:" + output.device;

/** An output as a row. `blocked` says why it can't be used although it's there. */
export function outputChoice(o: CardOutput, blocked?: string | null): Choice {
  const status = o.available
    ? o.status && statusText[o.status]
    : (statusText[o.status ?? "offline"] ?? "Not available");
  return {
    value: outputKey(o),
    label: o.name,
    hint: [kinds[o.kind], blocked ?? status].filter(Boolean).join(" · "),
    disabled: !o.available || !!blocked,
  };
}

type Kind = CardSelection["type"];
const KINDS = [
  { value: "album", label: "Albums" },
  { value: "playlist", label: "Playlists" },
  { value: "station", label: "Stations" },
  { value: "scene", label: "Scenes" },
] as const;

function Pick({
  title,
  detail,
  art,
  onPick,
}: {
  title: string;
  detail: string;
  art?: string | undefined;
  onPick: () => void;
}) {
  return (
    <li className="app-stations__row">
      <Artwork src={art} seed={`${detail} — ${title}`} alt="" size={40} loading="lazy" />
      <span className="app-stations__text">
        <span>{title}</span>
        <span className="ta-secondary">{detail}</span>
      </span>
      <Button size="sm" aria-label={`Choose ${title}`} onClick={onPick}>
        Choose
      </Button>
    </li>
  );
}

const Picks = ({ none, children }: { none: string; children: ReactNode[] }) =>
  children.length ? (
    <ul className="app-stations__list">{children}</ul>
  ) : (
    <p className="ta-secondary">{none}</p>
  );

/** Everything a card can hold: albums, own playlists, saved stations and synced scenes. */
export function SelectionPicker({
  onPick,
}: {
  onPick: (selection: CardSelection, title: string) => void;
}) {
  const [kind, setKind] = useState<Kind>("album");
  const [query, setQuery] = useState("");
  const results = useSearch(library, query);
  const playlists = (usePlaylists("server").list ?? []).filter(canManage);
  const { view } = useScenes();
  const radio = useListeningApi("server", true)?.radio;
  const [stations, setStations] = useState<{ list: SavedStation[]; error: string | null } | null>(
    null,
  );
  useEffect(() => {
    if (kind !== "station" || !radio) return;
    let live = true;
    radio.list().then(
      (list) => live && setStations({ list, error: null }),
      (e: unknown) => live && setStations({ list: [], error: errorText(e) }),
    );
    return () => {
      live = false;
    };
  }, [kind, radio]);
  // Before a search, the newest albums: a card is often for something just added.
  const [recent, setRecent] = useState<Album[]>([]);
  useEffect(() => {
    let live = true;
    library
      .albums("added", 0, 30)
      .then((page) => live && setRecent(page.items))
      .catch(() => undefined); // Searching still works, and says what's wrong.
    return () => {
      live = false;
    };
  }, []);
  const typed = query.trim() !== "";
  const albums = (typed ? (results.data?.albums ?? []) : recent).filter((a) => a.id > 0);
  const synced = !!view && view.scope !== "device" && !view.pending && !view.conflict;
  return (
    <div className="app-card-picker">
      <Segmented label="Kind of music" options={KINDS} value={kind} onChange={setKind} />
      {kind === "album" && (
        <TextField
          label="Search albums"
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      )}
      <div className="app-picker__results" aria-busy={results.searching}>
        {kind === "album" && results.error && <p className="app-error">{results.error}</p>}
        {kind === "album" && (results.data || (!typed && recent.length > 0)) && (
          <Picks none={`Nothing found for “${query.trim()}”.`}>
            {albums.slice(0, 30).map((a) => (
              <Pick
                key={a.id}
                title={a.title}
                detail={a.artist.name}
                art={artUrl(a.artwork?.id, 96)}
                onPick={() => onPick({ type: "album", id: a.id }, a.title)}
              />
            ))}
          </Picks>
        )}
        {kind === "playlist" && (
          <Picks none="You have no playlists of your own on the server.">
            {playlists.map((p) => (
              <Pick
                key={p.id}
                title={p.name}
                detail={playlistCount(p.trackCount)}
                art={artUrl(p.artworkIds[0], 96)}
                onPick={() => onPick({ type: "playlist", id: p.id }, p.name)}
              />
            ))}
          </Picks>
        )}
        {kind === "station" &&
          (stations?.error ? (
            <p className="app-error">{stations.error}</p>
          ) : (
            stations && (
              <Picks none="You have no saved stations.">
                {stations.list
                  .filter((s) => s.available)
                  .map((s) => (
                    <Pick
                      key={s.id}
                      title={s.name}
                      detail="Station"
                      onPick={() => onPick({ type: "station", id: s.id }, s.name)}
                    />
                  ))}
              </Picks>
            )
          ))}
        {kind === "scene" &&
          (synced ? (
            <Picks none="You have no listening scenes.">
              {view.scenes.map((s) => (
                <Pick
                  key={s.id}
                  title={s.name}
                  detail={describeScene(s).join(" · ") || "Scene"}
                  onPick={() => onPick({ type: "scene", id: s.id }, s.name)}
                />
              ))}
            </Picks>
          ) : (
            <p className="ta-secondary">
              Cards use the scenes on the server. Sync yours in Settings, under Playback.
            </p>
          ))}
      </div>
    </div>
  );
}
