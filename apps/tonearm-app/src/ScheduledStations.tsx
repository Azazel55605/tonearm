/** Scheduled stations: one programme that everyone who tunes in hears together. */
import { useEffect, useId, useState, type ReactNode } from "react";
import {
  CalendarClock,
  ListPlus,
  LogOut,
  Plus,
  Radio as RadioIcon,
  Square,
  Trash2,
  UserPlus,
} from "lucide-react";
import {
  Artwork,
  Button,
  Checkbox,
  Dialog,
  LiveBar,
  SelectField,
  TextField,
} from "@tonearm/design";
import { artUrl, errorText, library, server, trackArt } from "./bridge";
import {
  broadcasts,
  type Broadcast,
  type BroadcastDetail,
  type BroadcastDraft,
  type OwnedBroadcast,
  type Programme,
  type ProgrammeSource,
} from "./broadcasts";
import { LiveProgress, LiveSchedule, useLive, whenText } from "./live";
import type { ListeningApi } from "./listening";
import { hourLabel } from "./Connect";
import { SearchDialog } from "./MusicPicker";
import type { PlaylistSummary } from "./playlists";
import {
  MAX_PROGRAMMES,
  WEEK,
  clockText,
  dayName,
  daysText,
  draftError,
  localZone,
  nextProgramme,
  republishes,
  zones,
} from "./schedule";
import { Head, Problem } from "./screens";
import { joinLive, leaveLive, tunerStore, useTuner, type TunedStation } from "./tunerStore";

type Say = (message: string, problem?: boolean) => void;

/** Tune in, or leave. Joining plays on this device, so a receiver has to be left first. */
function TuneButton({
  station,
  blocked,
  say,
  primary = false,
  size,
}: {
  station: TunedStation;
  /** Why this player can't join now. */
  blocked?: string | null | undefined;
  say: Say;
  primary?: boolean;
  size?: "sm";
}) {
  const tuned = useTuner();
  const problem = (message: string) => say(message, true);
  if (tuned.station?.id === station.id)
    return (
      <Button
        {...(size && { size })}
        icon={<Square size={14} />}
        aria-label={`Leave ${station.name}`}
        onClick={() => void leaveLive(problem)}
      >
        Leave
      </Button>
    );
  return (
    <Button
      {...(size && { size })}
      variant={primary ? "primary" : "glass"}
      icon={<RadioIcon size={16} />}
      aria-label={`Join ${station.name} live`}
      disabled={!!blocked || tuned.joining !== null}
      onClick={() => void joinLive(station, problem)}
    >
      {tuned.joining === station.id ? "Joining…" : "Join live"}
    </Button>
  );
}

/** Discover: your stations and the ones you're invited to. */
export function BroadcastsSection({
  blocked,
  say,
  onOpen,
  onNew,
  version,
}: {
  blocked?: string | null | undefined;
  say: Say;
  onOpen: (station: Broadcast) => void;
  onNew: () => void;
  /** Changes after a station was made or deleted. */
  version?: unknown;
}) {
  const [list, setList] = useState<Broadcast[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { station } = useTuner();
  useEffect(() => {
    let live = true;
    broadcasts.list().then(
      (stations) => {
        if (!live) return;
        tunerStore.know(stations);
        setList(stations);
        setError(null);
      },
      (e: unknown) => live && setError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, [version]);
  return (
    <section className="app-discover__section" aria-labelledby="scheduled-title">
      <div className="app-discover__head">
        <h2 id="scheduled-title" className="ta-title">
          Scheduled stations
        </h2>
        <Button size="sm" icon={<Plus size={16} />} onClick={onNew}>
          New station
        </Button>
      </div>
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
      {blocked && !!list?.length && <p className="ta-secondary">{blocked}</p>}
      {list?.length === 0 ? (
        <p className="ta-secondary">
          A scheduled station plays its own programme by the clock. Everyone you invite hears the
          same thing at the same time.
        </p>
      ) : (
        <ul className="app-stations__list">
          {list?.map((s) => (
            <li key={s.id} className="app-stations__row">
              <Artwork src={artUrl(s.artworkId, 96)} seed={s.name} alt="" size={40} />
              <button type="button" className="app-stations__open" onClick={() => onOpen(s)}>
                <span>{s.name}</span>
                <span className="ta-secondary">
                  {[
                    station?.id === s.id && "Live here",
                    s.owner ? "Yours" : "Shared with you",
                    `${s.programmeCount} ${s.programmeCount === 1 ? "programme" : "programmes"}`,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </button>
              <TuneButton size="sm" station={s} blocked={blocked} say={say} />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

// Live page -------------------------------------------------------------------

function RequestDialog({
  station,
  onClose,
  onDone,
  say,
}: {
  station: TunedStation;
  onClose: () => void;
  onDone: () => void;
  say: Say;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <SearchDialog
      kind="track"
      title={`Request in ${station.name}`}
      note="Your request plays between the scheduled tracks. You can have one waiting at a time."
      library={library}
      label="Request"
      busy={busy}
      error={error}
      onClose={onClose}
      onTrack={(t) => {
        setBusy(true);
        setError(null);
        broadcasts.request(station.id, t.id).then(
          ({ startMs }) => {
            say(`${t.title} plays ${whenText(startMs)}`);
            onDone();
            onClose();
          },
          (e: unknown) => {
            setBusy(false);
            setError(errorText(e));
          },
        );
      }}
    />
  );
}

function ShareDialog({
  station,
  onClose,
  onChanged,
}: {
  station: OwnedBroadcast;
  onClose: () => void;
  onChanged: () => void;
}) {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const act = (action: Promise<unknown>, done?: () => void) => {
    setBusy(true);
    setError(null);
    action
      .then(
        () => {
          done?.();
          onChanged();
        },
        (e: unknown) => setError(errorText(e)),
      )
      .finally(() => setBusy(false));
  };
  const invite = () => {
    if (name.trim() && !busy) act(broadcasts.invite(station.id, name.trim()), () => setName(""));
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={`Share ${station.name}`}
      actions={
        <Button variant="primary" onClick={onClose}>
          Done
        </Button>
      }
    >
      <form
        className="app-station-form"
        onSubmit={(e) => {
          e.preventDefault();
          invite();
        }}
      >
        <p className="ta-secondary">
          People you invite can listen{station.requests ? " and request tracks" : ""}. They see the
          timetable, but not where its music comes from.
        </p>
        <TextField
          label="Account name"
          hint="The exact name of an account on this server."
          autoCapitalize="none"
          autoComplete="off"
          spellCheck={false}
          value={name}
          error={error}
          onChange={(e) => setName(e.target.value)}
        />
        <Button type="submit" icon={<UserPlus size={16} />} disabled={busy || !name.trim()}>
          Invite
        </Button>
        {station.members.length === 0 ? (
          <p className="ta-secondary">Only you can hear this station.</p>
        ) : (
          <ul className="app-stations__list" aria-label="Invited">
            {station.members.map((m) => (
              <li key={m.userId} className="app-stations__row">
                <span className="app-stations__text">{m.username}</span>
                <Button
                  size="sm"
                  disabled={busy}
                  aria-label={`Remove ${m.username}`}
                  onClick={() => act(broadcasts.revoke(station.id, m.userId))}
                >
                  Remove
                </Button>
              </li>
            ))}
          </ul>
        )}
      </form>
    </Dialog>
  );
}

function Timetable({
  zone,
  programmes,
}: {
  zone: string;
  programmes: Pick<Programme, "name" | "days" | "minute">[];
}) {
  const id = useId();
  const rows = [...programmes].sort((a, b) => a.minute - b.minute);
  return (
    <section className="app-discover__section" aria-labelledby={id}>
      <h2 id={id} className="ta-title">
        Timetable
      </h2>
      <ul className="app-timetable">
        {rows.map((p, i) => (
          <li key={i}>
            <span className="ta-data">{clockText(p.minute)}</span>
            <span>{p.name}</span>
            <span className="ta-secondary">{daysText(p.days)}</span>
          </li>
        ))}
      </ul>
      <p className="ta-tertiary">Times in {zone.replaceAll("_", " ")}.</p>
    </section>
  );
}

export function BroadcastScreen({
  id,
  name,
  blocked,
  say,
  listening,
  playlists,
  narrow,
  onGone,
}: {
  id: string;
  /** Shown until the station loads. */
  name: string;
  blocked?: string | null | undefined;
  say: Say;
  listening: ListeningApi | null;
  playlists: PlaylistSummary[];
  narrow: boolean;
  /** Deleted, or no longer shared with this account. */
  onGone: () => void;
}) {
  const view = useLive(id);
  const { live } = view;
  const [state, setState] = useState<{ detail: BroadcastDetail | null; error: string | null }>({
    detail: null,
    error: null,
  });
  const [tick, setTick] = useState(0);
  const [open, setOpen] = useState<"edit" | "share" | "request" | "delete" | "remove" | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let current = true;
    broadcasts.get(id).then(
      (detail) => {
        if (!current) return;
        tunerStore.know([detail]);
        setState({ detail, error: null });
      },
      (e: unknown) => current && setState((s) => ({ ...s, error: errorText(e) })),
    );
    return () => {
      current = false;
    };
  }, [id, tick]);
  const { detail } = state;
  const reload = () => {
    setTick((t) => t + 1);
    view.refresh();
  };
  const station = detail ?? live?.station;
  const tuned: TunedStation = station ?? { id, name, requests: false };
  const now = live?.queue[0];
  const track = now?.track?.id ? now.track : null;
  const end = (action: Promise<unknown>, done: string) => {
    setBusy(true);
    action.then(
      () => {
        setOpen(null);
        say(done);
        onGone();
      },
      (e: unknown) => {
        setBusy(false);
        say(errorText(e), true);
      },
    );
  };
  const error = view.error ?? state.error;
  if (!station && error) return <Problem message={error} />;
  return (
    <div className="app-station-page">
      <div className="app-station-page__now">
        <Artwork
          src={artUrl(station?.artworkId, 768) ?? (track ? trackArt(track, 768) : undefined)}
          seed={tuned.name}
          alt=""
          glow
          className="app-station-page__art"
        />
        <div className="app-station-page__info">
          <Head label="Scheduled station" title={tuned.name}>
            {now && <p className="ta-secondary">{now.programme}</p>}
          </Head>
          {now ? (
            <>
              <LiveBar detail={now.requested ? "Requested" : undefined} />
              <div>
                <p className="ta-title">{track?.title ?? "Unavailable track"}</p>
                {track && (
                  <p className="ta-secondary">
                    {track.artist.name} · {track.album.name}
                  </p>
                )}
              </div>
              <LiveProgress view={view} />
            </>
          ) : (
            live && (
              <p role="status">
                Off air.{" "}
                {live.nextProgrammeMs !== null &&
                  `The next programme starts ${whenText(live.nextProgrammeMs)}.`}
              </p>
            )
          )}
          <div className="app-actions">
            <TuneButton
              primary
              station={tuned}
              blocked={blocked ?? (live && !now ? "This station is off air." : null)}
              say={say}
            />
            {station?.requests && now && (
              <Button icon={<ListPlus size={16} />} onClick={() => setOpen("request")}>
                Request a track
              </Button>
            )}
            {detail?.owner === true && (
              <>
                <Button icon={<CalendarClock size={16} />} onClick={() => setOpen("edit")}>
                  Edit schedule
                </Button>
                <Button icon={<UserPlus size={16} />} onClick={() => setOpen("share")}>
                  Share
                </Button>
                <Button
                  variant="ghost"
                  icon={<Trash2 size={16} />}
                  onClick={() => setOpen("delete")}
                >
                  Delete station…
                </Button>
              </>
            )}
            {detail?.owner === false && (
              <Button variant="ghost" icon={<LogOut size={16} />} onClick={() => setOpen("remove")}>
                Remove from my list…
              </Button>
            )}
          </div>
          {blocked && <p className="ta-secondary">{blocked}</p>}
        </div>
      </div>
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
      {detail?.owner === true && detail.unavailable > 0 && (
        <p role="status">
          {detail.unavailable.toLocaleString()}{" "}
          {detail.unavailable === 1 ? "track is" : "tracks are"} no longer in the library. Edit the
          schedule and draw the music again to replace {detail.unavailable === 1 ? "it" : "them"}.
        </p>
      )}
      <div className="app-station-page__more">
        {live && (
          <div className="ta-queue">
            <LiveSchedule live={live} />
          </div>
        )}
        {detail && <Timetable zone={detail.timeZone} programmes={detail.programmes} />}
      </div>

      {open === "request" && (
        <RequestDialog
          station={tuned}
          say={say}
          onClose={() => setOpen(null)}
          onDone={view.refresh}
        />
      )}
      {open === "share" && detail?.owner === true && (
        <ShareDialog station={detail} onClose={() => setOpen(null)} onChanged={reload} />
      )}
      {open === "edit" && detail?.owner === true && (
        <ScheduleEditor
          station={detail}
          listening={listening}
          playlists={playlists}
          narrow={narrow}
          onClose={() => setOpen(null)}
          onSaved={(saved) => {
            setOpen(null);
            tunerStore.know([saved]);
            setState({ detail: saved, error: null });
            view.refresh();
            say(`Saved ${saved.name}`);
          }}
        />
      )}
      <Dialog
        open={open === "delete" || open === "remove"}
        onClose={() => setOpen(null)}
        title={open === "remove" ? `Remove ${tuned.name}?` : `Delete ${tuned.name}?`}
        actions={
          <>
            <Button onClick={() => setOpen(null)}>Keep station</Button>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() =>
                open === "remove"
                  ? end(
                      server
                        .get<{ user: { id: number } }>("auth/me")
                        .then((me) => broadcasts.revoke(id, me.user.id)),
                      `Removed ${tuned.name}`,
                    )
                  : end(broadcasts.remove(id), `Deleted ${tuned.name}`)
              }
            >
              {open === "remove" ? "Remove station" : "Delete station"}
            </Button>
          </>
        }
      >
        <p>
          {open === "remove"
            ? "You stop hearing it. Its owner can invite you again."
            : "It stops for everyone who listens. The music stays in the library."}
        </p>
      </Dialog>
    </div>
  );
}

// Schedule editor -------------------------------------------------------------

/** Music a programme can play, as one list. */
function useSources(listening: ListeningApi | null, playlists: PlaylistSummary[]) {
  const [more, setMore] = useState<{ value: string; label: string }[]>([]);
  useEffect(() => {
    if (!listening) return;
    let live = true;
    void Promise.allSettled([
      listening.mixes(),
      listening.discovery.list(),
      listening.radio.list(),
    ]).then(([mixes, recipes, stations]) => {
      if (!live) return;
      setMore([
        ...(mixes.status === "fulfilled" ? mixes.value : []).map((m) => ({
          value: `mix/${m.id}`,
          label: `${m.kind === "smart" ? "Smart playlist" : "Mix"}: ${m.name}`,
        })),
        ...(recipes.status === "fulfilled" ? recipes.value : [])
          .filter((r) => r.available)
          .map((r) => ({ value: `recipe/${r.id}`, label: `Recipe: ${r.name}` })),
        ...(stations.status === "fulfilled" ? stations.value : [])
          .filter((s) => s.available)
          .map((s) => ({ value: `station/${s.id}`, label: `Saved station: ${s.name}` })),
      ]);
    });
    return () => {
      live = false;
    };
  }, [listening]);
  return [
    ...playlists
      .filter((p) => p.trackCount > 0)
      .map((p) => ({ value: `playlist/${p.id}`, label: `Playlist: ${p.name}` })),
    ...more,
  ];
}

const valueOf = (s: ProgrammeSource) =>
  s.kind === "tracks" ? "tracks" : s.id ? `${s.kind}/${s.id}` : "";

const hours = Array.from({ length: 24 }, (_, h) => ({
  value: String(h),
  label: hourLabel(h),
}));
const minutesWith = (minute: number) =>
  [...new Set([...Array.from({ length: 12 }, (_, i) => i * 5), minute])]
    .sort((a, b) => a - b)
    .map((m) => ({ value: String(m), label: String(m).padStart(2, "0") }));

function ProgrammeFields({
  value: p,
  index,
  sources,
  onChange,
  onRemove,
}: {
  value: Programme;
  index: number;
  sources: { value: string; label: string }[];
  onChange: (next: Programme) => void;
  onRemove?: (() => void) | undefined;
}) {
  const source = p.source;
  const chosen = valueOf(source);
  const options = [
    ...(chosen ? [] : [{ value: "", label: "Choose music" }]),
    ...(source.kind === "tracks"
      ? [{ value: "tracks", label: `${source.trackIds.length.toLocaleString()} chosen tracks` }]
      : chosen && !sources.some((o) => o.value === chosen)
        ? [{ value: chosen, label: "The current source" }]
        : []),
    ...sources,
  ];
  const title = p.name.trim() || `Programme ${index + 1}`;
  return (
    <fieldset className="app-programme">
      <legend className="ta-label">{title}</legend>
      <TextField
        label="Programme name"
        value={p.name}
        onChange={(e) => onChange({ ...p, name: e.target.value })}
      />
      <SelectField
        label="Plays"
        value={chosen}
        options={options}
        onChange={(e) => {
          const [kind, ...rest] = e.target.value.split("/");
          if (kind && kind !== "tracks" && rest.length)
            onChange({
              ...p,
              source: { kind, id: rest.join("/") } as ProgrammeSource,
            });
        }}
      />
      <div className="app-programme__time">
        <SelectField
          label="Starts, hour"
          value={String(Math.floor(p.minute / 60))}
          options={hours}
          onChange={(e) =>
            onChange({ ...p, minute: Number(e.target.value) * 60 + (p.minute % 60) })
          }
        />
        <SelectField
          label="Minute"
          value={String(p.minute % 60)}
          options={minutesWith(p.minute % 60)}
          onChange={(e) =>
            onChange({ ...p, minute: p.minute - (p.minute % 60) + Number(e.target.value) })
          }
        />
      </div>
      <div className="app-scene-days" role="group" aria-label={`Days for ${title}`}>
        {WEEK.map((d) => (
          <Button
            key={d}
            size="sm"
            variant={p.days.includes(d) ? "glass" : "ghost"}
            aria-pressed={p.days.includes(d)}
            aria-label={dayName(d, "long")}
            onClick={() =>
              onChange({
                ...p,
                days: p.days.includes(d)
                  ? p.days.filter((o) => o !== d)
                  : [...p.days, d].sort((a, b) => a - b),
              })
            }
          >
            {dayName(d)}
          </Button>
        ))}
      </div>
      {onRemove && (
        <Button
          size="sm"
          variant="ghost"
          icon={<Trash2 size={16} />}
          aria-label={`Remove ${title}`}
          onClick={onRemove}
        >
          Remove programme
        </Button>
      )}
    </fieldset>
  );
}

const draftOf = (s: OwnedBroadcast): BroadcastDraft => ({
  name: s.name,
  timeZone: s.timeZone,
  artworkId: s.artworkId,
  requests: s.requests,
  programmes: s.programmes,
});

/** Makes a station, or changes one. Says beforehand when saving restarts its clock. */
export function ScheduleEditor({
  station: opened,
  listening,
  playlists,
  narrow,
  onClose,
  onSaved,
}: {
  station: OwnedBroadcast | null;
  listening: ListeningApi | null;
  playlists: PlaylistSummary[];
  narrow: boolean;
  onClose: () => void;
  onSaved: (saved: OwnedBroadcast) => void;
}) {
  const [station, setStation] = useState(opened);
  const [draft, setDraft] = useState<BroadcastDraft>(() =>
    opened
      ? draftOf(opened)
      : {
          name: "",
          timeZone: localZone(),
          artworkId: null,
          requests: false,
          programmes: [nextProgramme([])],
        },
  );
  // Rows keep their identity while others are removed.
  const [keys, setKeys] = useState(() => draft.programmes.map((_, i) => i));
  const [redraw, setRedraw] = useState(false);
  const [cover, setCover] = useState(false);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const sources = useSources(listening, playlists);
  const [zoneOptions] = useState(() =>
    zones(draft.timeZone).map((z) => ({ value: z, label: z.replaceAll("_", " ") })),
  );
  const invalid = draftError(draft);
  const restarts = !!station && (redraw || republishes(station, draft));
  const conflict = !!error && /changed this station/i.test(error);
  const change = (patch: Partial<BroadcastDraft>) => setDraft((d) => ({ ...d, ...patch }));
  const setProgrammes = (edit: (list: Programme[]) => Programme[]) =>
    setDraft((d) => ({ ...d, programmes: edit(d.programmes) }));

  const save = () => {
    setTried(true);
    if (invalid || busy) return;
    setBusy(true);
    setError(null);
    const clean: BroadcastDraft = {
      ...draft,
      name: draft.name.trim(),
      programmes: draft.programmes.map((p) => ({ ...p, name: p.name.trim() })),
    };
    (station
      ? broadcasts.update(station.id, station.revision, clean, redraw)
      : broadcasts.create(clean)
    ).then(onSaved, (e: unknown) => {
      setBusy(false);
      setError(errorText(e));
    });
  };
  const reload = () => {
    if (!station) return;
    setBusy(true);
    broadcasts.get(station.id).then(
      (latest) => {
        setBusy(false);
        if (!latest.owner) return onClose();
        setStation(latest);
        setDraft(draftOf(latest));
        setKeys(latest.programmes.map((_, i) => i));
        setRedraw(false);
        setError(null);
      },
      (e: unknown) => {
        setBusy(false);
        setError(errorText(e));
      },
    );
  };
  const warning: ReactNode = restarts
    ? "Saving publishes the schedule again: the current programme starts from its first track for everyone, and waiting requests are cleared."
    : station
      ? "Listeners keep their place. Later changes to a playlist don’t reach the station until you draw the music again."
      : "The current programme starts when you save. The station keeps a copy of the music it plays now.";
  return (
    <Dialog
      open
      onClose={onClose}
      variant={narrow ? "sheet" : "dialog"}
      title={station ? "Edit schedule" : "New scheduled station"}
      className="app-schedule"
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={busy || conflict} onClick={save}>
            {station ? "Save changes" : "Create station"}
          </Button>
        </>
      }
    >
      <div className="app-station-form">
        <TextField
          label="Station name"
          value={draft.name}
          onChange={(e) => change({ name: e.target.value })}
        />
        <div className="app-schedule__cover">
          <Artwork
            src={artUrl(draft.artworkId, 192)}
            seed={draft.name || "Station"}
            alt=""
            size={64}
          />
          <Button size="sm" onClick={() => setCover(true)}>
            Choose cover
          </Button>
          {draft.artworkId != null && (
            <Button size="sm" variant="ghost" onClick={() => change({ artworkId: null })}>
              Use the current track’s
            </Button>
          )}
        </div>
        <SelectField
          label="Time zone"
          value={draft.timeZone}
          options={zoneOptions}
          onChange={(e) => change({ timeZone: e.target.value })}
        />
        <h3 className="ta-title">Programmes</h3>
        <p className="ta-secondary">Each one repeats its music until the next one starts.</p>
        {draft.programmes.map((p, i) => (
          <ProgrammeFields
            key={keys[i]}
            index={i}
            value={p}
            sources={sources}
            onChange={(next) => setProgrammes((l) => l.map((o, k) => (k === i ? next : o)))}
            onRemove={
              draft.programmes.length > 1
                ? () => {
                    setProgrammes((l) => l.filter((_, k) => k !== i));
                    setKeys((l) => l.filter((_, k) => k !== i));
                  }
                : undefined
            }
          />
        ))}
        <Button
          icon={<Plus size={16} />}
          disabled={draft.programmes.length >= MAX_PROGRAMMES}
          onClick={() => {
            setProgrammes((l) => [...l, nextProgramme(l)]);
            setKeys((l) => [...l, Math.max(-1, ...l) + 1]);
          }}
        >
          Add programme
        </Button>
        <Checkbox
          label="Let listeners request tracks"
          hint="Requests play between the scheduled tracks. Turning this off removes waiting ones."
          checked={!!draft.requests}
          onChange={(e) => change({ requests: e.target.checked })}
        />
        {station && (
          <Checkbox
            label="Draw the music again"
            hint="Picks up changes to playlists, mixes, recipes and saved stations."
            checked={redraw}
            onChange={(e) => setRedraw(e.target.checked)}
          />
        )}
        <p className="app-schedule__note" role="status">
          {warning}
        </p>
        {((tried && invalid) || error) && (
          <p className="app-error" role="alert">
            {error ?? invalid}
          </p>
        )}
        {conflict && (
          <Button disabled={busy} onClick={reload}>
            Reload station and discard my edits
          </Button>
        )}
      </div>
      {cover && (
        <SearchDialog
          kind="album"
          title="Choose a cover"
          library={library}
          label="Use"
          onClose={() => setCover(false)}
          onAlbum={(a) => {
            change({ artworkId: a.artwork?.id ?? null });
            setCover(false);
          }}
        />
      )}
    </Dialog>
  );
}
