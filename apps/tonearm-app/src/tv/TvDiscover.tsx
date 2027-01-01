import { useEffect, useRef, useState } from "react";
import { Earth, Orbit } from "lucide-react";
import { Dialog } from "@tonearm/design";
import { artUrl, errorText, trackArt } from "../bridge";
import { broadcasts, type Broadcast } from "../broadcasts";
import { drawRecipe } from "../Discover";
import type { MixPreview } from "../discovery";
import { useLive, whenText } from "../live";
import { useListeningApi } from "../listening";
import { MODES, emptyText } from "../mix";
import { joinLive, leaveLive, tunerStore, useTuner } from "../tunerStore";
import { useTv } from "./context";
import { tvId } from "./nav";
import { TvError, TvRow, TvTile, useTvLoad } from "./parts";
import { tvPlayer } from "./player";

/** What's on, and joining or leaving. */
function StationMenu({ station, onClose }: { station: Broadcast | null; onClose: () => void }) {
  const { say, push } = useTv();
  const tuned = useTuner();
  const { live, error } = useLive(station?.id ?? null);
  const now = live?.queue[0];
  const following = !!station && tuned.station?.id === station.id;
  const action = useRef<HTMLButtonElement>(null);
  // showModal focuses Close first. Enter should act on the selected station.
  useEffect(() => {
    if (station) action.current?.focus();
  }, [station]);
  return (
    <Dialog open={!!station} onClose={onClose} title={station?.name ?? ""} className="tv-menu">
      {station && (
        <div className="tv-menu__actions">
          <p className="tv-hint" role="status">
            {error
              ? error
              : now
                ? `${now.programme}: ${now.track?.title ?? "unavailable track"}`
                : live
                  ? `Off air.${live.nextProgrammeMs === null ? "" : ` The next programme starts ${whenText(live.nextProgrammeMs)}.`}`
                  : "Tuning in…"}
          </p>
          {following ? (
            <button
              ref={action}
              type="button"
              className="tv-menu__item"
              data-tv-default
              onClick={() => void leaveLive(say).then(onClose)}
            >
              Leave
            </button>
          ) : (
            <button
              ref={action}
              type="button"
              className="tv-menu__item"
              data-tv-default
              // Never disabled: the remote skips disabled buttons and would lose its place.
              onClick={() => {
                if (tuned.joining) return;
                void joinLive(station, say).then(() => {
                  if (tunerStore.getSnapshot().station?.id !== station.id) return;
                  onClose();
                  push({ name: "now" });
                });
              }}
            >
              {tuned.joining === station.id ? "Joining…" : "Join live"}
            </button>
          )}
        </div>
      )}
    </Dialog>
  );
}

/** Picks, recipes and scheduled stations to play. They're made on a phone or computer. */
export function TvDiscover() {
  const { scope, say, push } = useTv();
  const api = useListeningApi(scope, true)?.discovery;
  const tuned = useTuner();
  const [station, setStation] = useState<Broadcast | null>(null);
  const [drawing, setDrawing] = useState(false);
  const { data, error, loading } = useTvLoad(async () => {
    if (!api) throw new Error("Discover needs the server.");
    const [recipes, stations, ...picks] = await Promise.allSettled([
      api.list(),
      scope === "server" ? broadcasts.list() : Promise.resolve([]),
      ...MODES.map(({ value }) => api.picks({ mode: value })),
    ]);
    const first = picks[0];
    // Nothing at all came back: show why rather than an empty page.
    if (first?.status === "rejected" && recipes.status === "rejected") throw first.reason;
    if (stations.status === "fulfilled") tunerStore.know(stations.value);
    return {
      recipes: recipes.status === "fulfilled" ? recipes.value : [],
      stations: stations.status === "fulfilled" ? stations.value : [],
      picks: MODES.map((mode, i) => {
        const result = picks[i];
        return {
          ...mode,
          entries:
            result?.status === "fulfilled" ? (result.value as MixPreview).entries.slice(0, 12) : [],
        };
      }).filter((p) => p.entries.length),
    };
  }, scope);
  if (error) return <TvError message={error} />;
  if (loading || !data) return <div className="tv-page" aria-busy="true" />;

  const { picks, recipes, stations } = data;
  const failed = (e: unknown) => say(errorText(e));
  const order = [
    picks.length && "picks",
    recipes.length && "recipes",
    stations.length && "stations",
  ];
  const starts = order.find(Boolean);
  return (
    <div className="tv-page tv-scroll">
      <h1 className="tv-visually-hidden">Discover</h1>
      {!picks.length && <p className="tv-empty">{emptyText({})}</p>}
      {picks.map(({ value, label, entries }, row) => (
        <TvRow key={value} title={label} id={tvId("discover", value)}>
          {entries.map(({ track, reasons }, i) => (
            <TvTile
              key={track.id}
              initial={starts === "picks" && row === 0 && i === 0}
              id={tvId("discover", value, track.id)}
              title={track.title}
              subtitle={reasons[0] ?? track.artist.name}
              cover={trackArt(track, 256)}
              seed={`${track.artist.name} — ${track.album.name}`}
              onSelect={() =>
                tvPlayer
                  .play(
                    entries.map((e) => e.track),
                    i,
                  )
                  .catch(failed)
              }
            />
          ))}
        </TvRow>
      ))}
      {recipes.length > 0 && api && (
        <TvRow title="Recipes" id="tv-discover-recipes">
          {recipes.map((r, i) => (
            <TvTile
              key={r.id}
              initial={starts === "recipes" && i === 0}
              id={tvId("recipe", r.id)}
              title={r.name}
              subtitle={r.available ? "Plays a new mix" : "Source unavailable"}
              onSelect={() => {
                if (drawing) return;
                setDrawing(true);
                say(`Picking tracks for ${r.name}…`);
                drawRecipe(api, r.id)
                  .then((tracks) => tvPlayer.play(tracks, 0))
                  .then(() => push({ name: "now" }), failed)
                  .finally(() => setDrawing(false));
              }}
            />
          ))}
        </TvRow>
      )}
      {stations.length > 0 && (
        <TvRow title="Scheduled stations" id="tv-discover-stations">
          {stations.map((s, i) => (
            <TvTile
              key={s.id}
              initial={starts === "stations" && i === 0}
              id={tvId("station", s.id)}
              title={s.name}
              subtitle={
                tuned.station?.id === s.id ? "Live here" : s.owner ? "Yours" : "Shared with you"
              }
              cover={artUrl(s.artworkId, 256)}
              seed={s.name}
              onSelect={() => setStation(s)}
            />
          ))}
        </TvRow>
      )}
      <TvRow title="Explore" id="tv-discover-explore">
        {(
          [
            ["map", "Music map", "Where artists come from", Earth],
            ["universe", "Music universe", "Tracks that sound alike", Orbit],
          ] as const
        ).map(([name, title, detail, Icon], i) => (
          <button
            key={name}
            type="button"
            id={tvId("discover", name)}
            className="tv-tile"
            data-tv-default={(!starts && i === 0) || undefined}
            onClick={() => push({ name })}
          >
            <span className="tv-tile__art tv-tile__art--icon">
              <Icon aria-hidden="true" size={40} />
            </span>
            <span className="tv-tile__title">{title}</span>
            <span className="tv-tile__subtitle">{detail}</span>
          </button>
        ))}
      </TvRow>
      {!recipes.length && !stations.length && (
        <p className="tv-hint">
          Save mix recipes{scope === "server" ? " and scheduled stations" : ""} in Tonearm on a
          phone or computer to play them here.
        </p>
      )}
      <StationMenu station={station} onClose={() => setStation(null)} />
    </div>
  );
}
