/** The music map and the music universe, for the app and the browser player. */
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Compass, Play, RefreshCw, Sparkles, MicVocal, AudioLines } from "lucide-react";
import type {
  ArtistPoint,
  MapQuery,
  MusicMap,
  MusicProfile,
  MusicUniverse,
  OriginEdit,
  UniverseQuery,
} from "../types/exploration";
import { ArtistMap } from "./ArtistMap";
import { Artwork } from "./Artwork";
import { Button, IconButton } from "./Button";
import { Dialog } from "./Dialog";
import { EmptyState } from "./EmptyState";
import { TextField } from "./Form";
import { Glass } from "./Glass";
import { OriginForm, originDraft } from "./OriginForm";
import { Segmented } from "./Segmented";
import { SoundGraph, neighboursOf } from "./SoundGraph";

const message = (e: unknown) =>
  typeof e === "string"
    ? e
    : e instanceof Error && e.message
      ? e.message
      : "Something went wrong. Try again.";
const PAGE = 500;
/** Beyond this many artists, the rest load on request. */
const AUTO = 5000;
const ROWS = 60;

export const songs = (n: number) => `${n.toLocaleString("en")} ${n === 1 ? "track" : "tracks"}`;

/** What's known about an unmapped artist. Clues for whoever places them, never an origin. */
export function originClues(p: ArtistPoint): string | null {
  const area = [p.areaHint, p.countryHint].filter(Boolean).join(", ");
  const clues = [p.beginArea && `began in ${p.beginArea}`, area && `linked with ${area}`];
  const text = clues.filter(Boolean).join("; ");
  return text ? `MusicBrainz has clues, not a confirmed origin: ${text}.` : null;
}

function Problem({ text, onRetry }: { text: string; onRetry: () => void }) {
  return (
    <div className="ta-explore__problem" role="alert">
      <p>{text}</p>
      <Button size="sm" onClick={onRetry}>
        Try again
      </Button>
    </div>
  );
}

function Row({
  art,
  seed,
  title,
  detail,
  on,
  onSelect,
  onPlay,
  busy,
}: {
  art: string | undefined;
  seed: string;
  title: string;
  detail: string;
  on: boolean;
  onSelect: () => void;
  onPlay: () => void;
  busy: boolean;
}) {
  return (
    <li className="ta-explore__row" data-on={on || undefined}>
      <button type="button" className="ta-explore__pick" aria-pressed={on} onClick={onSelect}>
        <Artwork src={art} seed={seed} alt="" size={40} />
        <span>
          <span>{title}</span>
          <span className="ta-secondary">{detail}</span>
        </span>
      </button>
      <IconButton
        label={`Play ${title}`}
        icon={<Play size={18} />}
        disabled={busy}
        onClick={onPlay}
      />
    </li>
  );
}

/** A long list, a part at a time. */
function useRows<T>(items: readonly T[], key: string) {
  const [shown, setShown] = useState({ key, count: ROWS });
  const count = shown.key === key ? shown.count : ROWS;
  const more = items.length > count && (
    <Button variant="ghost" onClick={() => setShown({ key, count: count + ROWS })}>
      Show more
    </Button>
  );
  return { rows: items.slice(0, count), more };
}

/** The selection beside the picture on wide screens, in a sheet on phones. */
function Selection({
  narrow,
  open,
  title,
  onClose,
  empty,
  children,
}: {
  narrow: boolean;
  open: boolean;
  title: string;
  onClose: () => void;
  empty: ReactNode;
  children: ReactNode;
}) {
  if (narrow)
    return (
      <Dialog open={open} onClose={onClose} title={title} variant="sheet" swipeToClose>
        <div className="ta-explore__card">{open && children}</div>
      </Dialog>
    );
  return (
    <Glass as="aside" level="regular" className="ta-explore__side" aria-label="Selection">
      <div className="ta-explore__card">
        {open ? (
          <>
            <h3 className="ta-title">{title}</h3>
            {children}
          </>
        ) : (
          empty
        )}
      </div>
    </Glass>
  );
}

/** Runs one action at a time and keeps what went wrong. */
function useWork() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = (work: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    void work()
      .catch((e: unknown) => setError(message(e)))
      .finally(() => setBusy(false));
  };
  const alert = error && (
    <p className="ta-explore__error" role="alert">
      {error}
    </p>
  );
  return { busy, run, alert };
}

export interface MusicMapPageProps {
  load: (query: MapQuery) => Promise<MusicMap>;
  art: (artworkId: number | null) => string | undefined;
  /** Plays this artist's tracks. */
  onPlay: (artist: ArtistPoint) => Promise<unknown>;
  onArtist?: ((artist: ArtistPoint) => void) | undefined;
  onCredits?: ((artist: ArtistPoint) => void) | undefined;
  /** Saves a place, where the listener may: the device library. */
  onOrigin?: ((edit: OriginEdit) => Promise<unknown>) | undefined;
  /** Who can place artists, when it isn't the listener. */
  note?: string | undefined;
  narrow?: boolean;
}

type Shown = "all" | "mapped" | "unmapped";

export function MusicMapPage({
  load,
  art,
  onPlay,
  onArtist,
  onCredits,
  onOrigin,
  note,
  narrow = false,
}: MusicMapPageProps) {
  const [typed, setTyped] = useState("");
  const [q, setQ] = useState("");
  const [shown, setShown] = useState<Shown>("all");
  const [round, setRound] = useState(0);
  const [limit, setLimit] = useState(AUTO);
  const [page, setPage] = useState<{
    q: string;
    items: ArtistPoint[];
    total: number;
    unknown: number;
    done: boolean;
  } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<number[]>([]);
  const [placing, setPlacing] = useState<ArtistPoint | null>(null);
  const [draft, setDraft] = useState(originDraft(null));
  const { busy, run, alert } = useWork();
  const save = useWork();

  useEffect(() => {
    const timer = setTimeout(() => setQ(typed.trim()), 250);
    return () => clearTimeout(timer);
  }, [typed]);
  useEffect(() => {
    let live = true;
    void (async () => {
      let items: ArtistPoint[] = [];
      try {
        for (;;) {
          const next = await load({ q, limit: PAGE, offset: items.length });
          if (!live) return;
          items = [...items, ...next.items];
          const done = !next.items.length || items.length >= next.total;
          setPage({ q, items, total: next.total, unknown: next.unknown, done });
          setError(null);
          if (done || items.length >= limit) return;
        }
      } catch (e) {
        if (live) setError(message(e));
      }
    })();
    return () => {
      live = false;
    };
  }, [load, q, round, limit]);

  const items = useMemo(() => page?.items ?? [], [page]);
  const pins = useMemo(
    () =>
      items.flatMap(({ artistId, artist, origin }) =>
        origin
          ? [
              {
                id: artistId,
                name: artist,
                place: origin.label,
                latitude: origin.latitude,
                longitude: origin.longitude,
              },
            ]
          : [],
      ),
    [items],
  );
  const listed = items.filter((p) => shown === "all" || (shown === "mapped") === !!p.origin);
  const { rows, more } = useRows(listed, `${q}/${shown}`);
  const chosen = items.filter((p) => selected.includes(p.artistId));
  const one = chosen.length === 1 ? chosen[0] : undefined;
  const mapped = page ? page.total - page.unknown : 0;
  const play = (p: ArtistPoint) => run(() => onPlay(p));
  const place = (p: ArtistPoint) => {
    setDraft(originDraft(p.origin));
    setPlacing(p);
  };
  const store = (p: ArtistPoint, origin: ArtistPoint["origin"]) =>
    save.run(async () => {
      await onOrigin?.({ artistId: p.artistId, artist: p.artist, origin });
      setPlacing(null);
      setRound((r) => r + 1);
    });

  if (!page && error) return <Problem text={error} onRetry={() => setRound((r) => r + 1)} />;
  if (page && !page.total && !page.q)
    return (
      <EmptyState
        icon={<MicVocal size={22} />}
        title="No artists yet"
        body="Artists appear here once the library has music in it."
      />
    );
  return (
    <div className="ta-explore" data-narrow={narrow || undefined} aria-busy={!page}>
      <div className="ta-explore__top">
        <div className="ta-explore__picture">
          <ArtistMap pins={pins} selected={selected} onSelect={setSelected} />
          {page && !pins.length && (
            <p className="ta-explore__over ta-secondary">
              {page.q
                ? "None of these artists are on the map."
                : "Nobody is on the map yet. Every artist is in the list below."}
            </p>
          )}
        </div>
        <Selection
          narrow={narrow}
          open={chosen.length > 0}
          title={one ? one.artist : (chosen[0]?.origin?.label ?? "")}
          onClose={() => setSelected([])}
          empty={
            <>
              <h3 className="ta-title">
                {page
                  ? `${mapped.toLocaleString("en")} of ${page.total.toLocaleString("en")} on the map`
                  : "Loading artists…"}
              </h3>
              <p className="ta-secondary">
                Select a marker or an artist. Only origins someone has documented are shown.
                Everyone else is in the list as unmapped.
              </p>
              {note && <p className="ta-tertiary">{note}</p>}
            </>
          }
        >
          {one ? (
            <>
              <Artwork
                src={art(one.artworkId)}
                seed={one.artist}
                alt=""
                className="ta-explore__art"
              />
              <p className="ta-secondary">{songs(one.trackCount)}</p>
              {one.origin ? (
                <p>
                  From {one.origin.label}
                  <span className="ta-tertiary ta-explore__source">
                    Source: {one.origin.source}
                  </span>
                </p>
              ) : (
                <p className="ta-secondary">{originClues(one) ?? "No origin documented."}</p>
              )}
              <div className="ta-explore__actions">
                <Button
                  variant="primary"
                  icon={<Play size={16} />}
                  disabled={busy}
                  onClick={() => play(one)}
                >
                  Play
                </Button>
                {onArtist && <Button onClick={() => onArtist(one)}>View artist</Button>}
                {onCredits && one.personId && (
                  <Button variant="ghost" onClick={() => onCredits(one)}>
                    View credits
                  </Button>
                )}
                {onOrigin && (
                  <Button variant="ghost" onClick={() => place(one)}>
                    {one.origin ? "Change place" : "Add to the map"}
                  </Button>
                )}
              </div>
              {!one.origin && note && <p className="ta-tertiary">{note}</p>}
            </>
          ) : (
            <ul className="ta-explore__near" role="list">
              {chosen.map((p) => (
                <Row
                  key={p.artistId}
                  art={art(p.artworkId)}
                  seed={p.artist}
                  title={p.artist}
                  detail={songs(p.trackCount)}
                  on={false}
                  busy={busy}
                  onSelect={() => setSelected([p.artistId])}
                  onPlay={() => play(p)}
                />
              ))}
            </ul>
          )}
          {alert}
        </Selection>
      </div>
      <div className="ta-explore__tools">
        <Segmented<Shown>
          label="Artists shown"
          value={shown}
          onChange={setShown}
          options={[
            { value: "all", label: "All" },
            { value: "mapped", label: "On the map" },
            { value: "unmapped", label: "Unmapped" },
          ]}
        />
        <TextField
          label="Search artists and places"
          hideLabel
          type="search"
          placeholder="Search artists and places"
          value={typed}
          maxLength={200}
          onChange={(e) => setTyped(e.target.value)}
        />
      </div>
      {error && <Problem text={error} onRetry={() => setRound((r) => r + 1)} />}
      {chosen.length === 0 && alert}
      {page && !listed.length && (
        <p className="ta-secondary" role="status">
          {page.q
            ? "No artists match."
            : shown === "mapped"
              ? "Nobody is on the map yet."
              : "Every artist is on the map."}
        </p>
      )}
      <ul className="ta-explore__list" role="list" aria-label="Artists">
        {rows.map((p) => (
          <Row
            key={p.artistId}
            art={art(p.artworkId)}
            seed={p.artist}
            title={p.artist}
            detail={`${songs(p.trackCount)} · ${p.origin?.label ?? "Unmapped"}`}
            on={selected.includes(p.artistId)}
            busy={busy}
            onSelect={() => setSelected([p.artistId])}
            onPlay={() => play(p)}
          />
        ))}
      </ul>
      {more ||
        (page && !page.done && items.length >= limit && (
          <Button variant="ghost" onClick={() => setLimit((l) => l + AUTO)}>
            Load more artists
          </Button>
        ))}
      <Dialog
        open={placing !== null}
        onClose={() => setPlacing(null)}
        title={placing ? `Where ${placing.artist} comes from` : ""}
      >
        {placing && (
          <OriginForm
            value={draft}
            onChange={setDraft}
            busy={save.busy}
            onSave={(pin) => store(placing, pin)}
            onReset={placing.origin ? () => store(placing, null) : undefined}
          >
            {originClues(placing) && <p className="ta-secondary">{originClues(placing)}</p>}
            {save.alert}
          </OriginForm>
        )}
      </Dialog>
    </div>
  );
}

/** "124 BPM · A minor · Energetic, bright". */
export function profileText(p: MusicProfile): string {
  const traits = [
    p.energy >= 60 ? "energetic" : p.energy <= 35 ? "calm" : null,
    p.rhythm >= 65 ? "rhythmic" : null,
    p.bass >= 65 ? "bass-heavy" : null,
    p.brightness >= 60 ? "bright" : p.brightness <= 30 ? "warm" : null,
  ].filter(Boolean);
  const words = traits.join(", ");
  return [
    p.bpm !== null && `${Math.round(p.bpm)} BPM`,
    p.key,
    words && words[0]?.toUpperCase() + words.slice(1),
  ]
    .filter(Boolean)
    .join(" · ");
}

export interface MusicUniversePageProps {
  load: (query: UniverseQuery) => Promise<MusicUniverse>;
  art: (artworkId: number | null) => string | undefined;
  /** Plays these tracks in order. */
  onPlay: (trackIds: number[]) => Promise<unknown>;
  onArtist?: ((node: MusicUniverse["nodes"][number]) => void) | undefined;
  /** How tracks get analysed here, for a library without any. */
  analysisHint: string;
  narrow?: boolean;
}

const newSeed = () => Math.floor(Math.random() * 2 ** 32);

export function MusicUniversePage({
  load,
  art,
  onPlay,
  onArtist,
  analysisHint,
  narrow = false,
}: MusicUniversePageProps) {
  // One overview for this visit; "Show others" draws a new one.
  const [seed, setSeed] = useState(newSeed);
  const [focus, setFocus] = useState<{ id: number; title: string } | null>(null);
  const [round, setRound] = useState(0);
  const [data, setData] = useState<MusicUniverse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const { busy, run, alert } = useWork();
  const focusId = focus?.id;
  const limit = narrow ? 48 : 96;
  const latest = useRef(load);
  useEffect(() => {
    latest.current = load;
  });
  useEffect(() => {
    let live = true;
    latest.current(focusId === undefined ? { seed, limit } : { trackId: focusId, limit }).then(
      (next) => {
        if (!live) return;
        setData(next);
        setSelected(next.focus);
        setError(null);
        setLoading(false);
      },
      (e: unknown) => {
        if (!live) return;
        // The track went away or lost its analysis: back to the overview.
        if (focusId !== undefined) {
          setNotice("That track can’t be explored right now. Showing the overview.");
          setFocus(null);
          return;
        }
        setError(message(e));
        setLoading(false);
      },
    );
    return () => {
      live = false;
    };
  }, [focusId, seed, limit, round]);
  const go = (next: { id: number; title: string } | null, fresh = false) => {
    setNotice(null);
    setLoading(true);
    setFocus(next);
    if (fresh) setSeed(newSeed());
  };
  const { rows, more } = useRows(data?.nodes ?? [], `${focusId ?? ""}/${seed}`);

  if (error)
    return (
      <Problem
        text={error}
        onRetry={() => {
          setError(null);
          setLoading(true);
          setRound((r) => r + 1);
        }}
      />
    );
  if (!data) return <div className="ta-explore__loading" aria-busy="true" />;
  const { coverage, nodes } = data;
  if (!nodes.length)
    return (
      <EmptyState
        icon={<AudioLines size={22} />}
        title={coverage.total ? "No tracks analysed yet" : "No tracks yet"}
        body={
          coverage.total
            ? analysisHint
            : "Tracks appear here once the library has music and it’s been analysed."
        }
      />
    );
  const node = nodes.find((n) => n.trackId === selected);
  const near = node ? neighboursOf(data, node.trackId) : [];
  return (
    <div className="ta-explore" data-narrow={narrow || undefined} aria-busy={loading}>
      <div className="ta-explore__tools">
        <p className="ta-secondary" role="status">
          {notice ??
            (focus
              ? `The ${nodes.length} tracks closest to ${focus.title}.`
              : nodes.length === 1
                ? "One track in the universe."
                : `${nodes.length} tracks, placed by how they sound.`)}{" "}
          {coverage.analysed.toLocaleString("en")} of {coverage.total.toLocaleString("en")}{" "}
          {coverage.total === 1 ? "track" : "tracks"} analysed.
        </p>
        {focus ? (
          <Button icon={<Compass size={16} />} disabled={loading} onClick={() => go(null)}>
            Back to overview
          </Button>
        ) : (
          coverage.analysed > nodes.length && (
            <Button
              icon={<RefreshCw size={16} />}
              disabled={loading}
              onClick={() => go(null, true)}
            >
              Show others
            </Button>
          )
        )}
      </div>
      <div className="ta-explore__top">
        <div className="ta-explore__picture">
          <SoundGraph universe={data} selected={selected} onSelect={setSelected} art={art} />
        </div>
        <Selection
          narrow={narrow}
          open={!!node}
          title={node?.title ?? ""}
          onClose={() => setSelected(null)}
          empty={
            <>
              <h3 className="ta-title">Music universe</h3>
              <p className="ta-secondary">
                Tracks that sound alike are joined. Energetic ones sit to the right, bright ones at
                the top. Select one to see what’s close to it.
              </p>
            </>
          }
        >
          {node && (
            <>
              <p className="ta-secondary">{node.artist}</p>
              <p className="ta-tertiary">{profileText(node.profile)}</p>
              <div className="ta-explore__actions">
                <Button
                  variant="primary"
                  icon={<Play size={16} />}
                  disabled={busy}
                  onClick={() => run(() => onPlay([node.trackId, ...near.map((n) => n.trackId)]))}
                >
                  Play with the closest
                </Button>
                {focusId !== node.trackId && (
                  <Button
                    icon={<Sparkles size={16} />}
                    disabled={loading}
                    onClick={() => go({ id: node.trackId, title: node.title })}
                  >
                    Explore from here
                  </Button>
                )}
                {onArtist && (
                  <Button variant="ghost" onClick={() => onArtist(node)}>
                    View artist
                  </Button>
                )}
              </div>
              {near.length > 0 && (
                <>
                  <h4 className="ta-label">Closest here</h4>
                  <ul className="ta-explore__near" role="list">
                    {near.map((n) => (
                      <Row
                        key={n.trackId}
                        art={art(n.artworkId)}
                        seed={`${n.artist} — ${n.title}`}
                        title={n.title}
                        detail={n.artist}
                        on={false}
                        busy={busy}
                        onSelect={() => setSelected(n.trackId)}
                        onPlay={() => run(() => onPlay([n.trackId]))}
                      />
                    ))}
                  </ul>
                </>
              )}
              {alert}
            </>
          )}
        </Selection>
      </div>
      {!node && alert}
      <ul className="ta-explore__list" role="list" aria-label="Tracks">
        {rows.map((n) => (
          <Row
            key={n.trackId}
            art={art(n.artworkId)}
            seed={`${n.artist} — ${n.title}`}
            title={n.title}
            detail={[n.artist, profileText(n.profile)].filter(Boolean).join(" · ")}
            on={n.trackId === selected}
            busy={busy}
            onSelect={() => setSelected(n.trackId)}
            onPlay={() => run(() => onPlay([n.trackId]))}
          />
        ))}
      </ul>
      {more}
    </div>
  );
}
