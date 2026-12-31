import { useEffect, useState } from "react";
import { Trash2 } from "lucide-react";
import { Button, ReorderableList, type ReorderableItem } from "@tonearm/design";
import type { Command, PlayerApi } from "../client";
import type { Known, Playback } from "./playback";
import { count } from "./text";

const ROWS = 100;
const PLAYED = 50;

function item(api: PlayerApi, id: string, track: Known): ReorderableItem {
  if (!track)
    return {
      id,
      title: track === null ? "Unavailable track" : "Loading…",
      artist: track === null ? "Not available to you" : "",
      durationSec: 0,
      unplayable: track === null,
    };
  return {
    id,
    title: track.title,
    artist: track.artist.name,
    album: track.album.name,
    artUrl: api.art(track.artworkId, 96),
    durationSec: track.durationMs / 1000,
  };
}

/** The selected output's queue in playing order, built and looked up only as far as it's shown. */
export function QueuePanel({
  api,
  playback: p,
  send,
}: {
  api: PlayerApi;
  playback: Playback;
  send: (command: Exclude<Command, { type: "load" | "insert" }>) => void;
}) {
  const [rows, setRows] = useState(ROWS);
  const [played, setPlayed] = useState(false);
  const { index, length, at, show } = p;
  const start = index + 1;
  const end = Math.min(length, start + rows);
  const before = played ? Math.max(0, index - PLAYED) : index;
  useEffect(() => show(before, end), [show, before, end]);

  const range = (from: number, to: number) => {
    // Named by track and how often it came before, so a row keeps its identity as it moves.
    const seen = new Map<number, number>();
    const places = new Map<string, number>();
    const items: ReorderableItem[] = [];
    for (let i = from; i < to; i++) {
      const entry = at(i);
      if (!entry) break;
      const nth = seen.get(entry.id) ?? 0;
      seen.set(entry.id, nth + 1);
      const id = `${entry.id}-${nth}`;
      places.set(id, i);
      items.push(item(api, id, entry.track));
    }
    return { items, places };
  };
  const next = range(start, end);
  const history = range(before, index);
  const current = at(index);
  const left = length - start;
  const act = (type: "jump" | "remove", places: Map<string, number>) => (id: string) => {
    const place = places.get(id);
    if (place !== undefined) send({ type, index: place });
  };

  if (!current)
    return (
      <p className="ta-secondary">
        {p.state
          ? "The queue is empty. Play something from the library to fill it."
          : "The queue appears once this output answers."}
      </p>
    );
  return (
    <fieldset className="player-lock player-queue" disabled={p.locked} aria-label="Queue">
      <div className="player-queue__head">
        <span className="ta-secondary">
          {left > 0 ? `${count(left, "track")} up next` : "Nothing up next"}
        </span>
        <Button
          size="sm"
          variant="ghost"
          icon={<Trash2 size={16} />}
          disabled={left <= 0}
          onClick={() => send({ type: "clearUpcoming" })}
        >
          Clear up next
        </Button>
      </div>
      {index > 0 && (
        <details open={played} onToggle={(e) => setPlayed(e.currentTarget.open)}>
          <summary className="ta-label">Played ({index.toLocaleString("en")})</summary>
          {played && (
            <ReorderableList
              label="Played"
              items={history.items}
              reorderable={false}
              onMove={() => {}}
              onPlay={act("jump", history.places)}
            />
          )}
        </details>
      )}
      <section aria-label="Playing now">
        <h3 className="ta-label">Playing now</h3>
        <ReorderableList
          label="Playing now"
          items={[item(api, "current", current.track)]}
          reorderable={false}
          onMove={() => {}}
          onPlay={() => send({ type: p.playing ? "pause" : "play" })}
        />
      </section>
      {next.items.length > 0 && (
        <section aria-label="Up next">
          <h3 className="ta-label">Up next</h3>
          <ReorderableList
            label="Up next"
            items={next.items}
            onMove={(from, to) => send({ type: "move", from: start + from, to: start + to })}
            onRemove={act("remove", next.places)}
            onPlay={act("jump", next.places)}
          />
          {end < length && (
            <Button variant="ghost" onClick={() => setRows((n) => n + ROWS)}>
              Show more
            </Button>
          )}
        </section>
      )}
    </fieldset>
  );
}
