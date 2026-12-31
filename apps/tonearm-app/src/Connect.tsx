import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { ChevronRight, MonitorSpeaker } from "lucide-react";
import {
  Button,
  Checkbox,
  DEFAULT_DISCOVERY,
  Dialog,
  DiscoverySlider,
  Glass,
  PlayerLevel,
  ReceiverStatusBadge,
  SelectField,
  SoundCard,
  TextField,
  discoveryText,
  type OutputSound,
  type ReceiverStatus,
} from "@tonearm/design";
import { errorText, server, type Track } from "./bridge";
import {
  connect,
  type Choice,
  type ConnectSettings,
  type ConnectTarget,
  type Directory,
  type Peer,
  type Schedule,
} from "./connectBridge";
import { ago } from "./listening";
import { useNoticeStore } from "./notices";
import { Head, Problem } from "./screens";
import { ViewTitle } from "./Views";
import { GroupMembers, ManagePlayers } from "./Sendspin";
import { isBrowserPlayer, isSendspinGroup } from "./sendspinBridge";
import type { CastRoute } from "./useCastPlayer";
import type { VolumeModel } from "./useVolume";

const options = (items: Choice[]) => items.map(({ id, name }) => ({ value: id, label: name }));
const clock = (ms: number) => {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};

// Settings ------------------------------------------------------------------------

/** One copy of the Connect settings, shared by the Playback and Tonearm Connect cards. */
const settingsStore = (() => {
  let value: ConnectSettings | null = null;
  let loading = false;
  const listeners = new Set<() => void>();
  const publish = (v: ConnectSettings) => {
    value = v;
    for (const l of listeners) l();
  };
  return {
    subscribe(l: () => void) {
      listeners.add(l);
      if (!value && !loading) {
        loading = true;
        void connect
          .settings()
          .then(
            (v) => {
              if (v) publish(v);
            },
            () => undefined,
          )
          .finally(() => {
            loading = false;
          });
      }
      return () => listeners.delete(l);
    },
    get: () => value,
    update: async (patch: Partial<ConnectSettings>) => {
      if (!value) return;
      publish(await connect.configure({ ...value, ...patch }));
    },
  };
})();

function useConnectSettings() {
  const prefs = useSyncExternalStore(settingsStore.subscribe, settingsStore.get);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const update = (patch: Partial<ConnectSettings>) => {
    setBusy(true);
    setError("");
    settingsStore
      .update(patch)
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false));
  };
  return { prefs, error, busy, update };
}

/** Settings → Tonearm Connect: whether other devices can play on this one. */
export function ConnectPreferences({ signedIn }: { signedIn: boolean }) {
  const { prefs, error, busy, update } = useConnectSettings();
  const [name, rename] = useState<string | null>(null);
  if (!signedIn || !prefs) return null;
  const shown = name ?? prefs.name;
  const saveName = () => {
    const next = shown.trim();
    rename(null);
    if (next && next !== prefs.name) update({ name: next });
  };
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="connect-title">
      <h2 id="connect-title" className="ta-title">
        Tonearm Connect
      </h2>
      <Checkbox
        label="Use this device as a player"
        hint="Control playback here from your other devices. Tonearm must be running. Only server music can play here."
        checked={prefs.enabled}
        disabled={busy}
        onChange={(e) => update({ enabled: e.target.checked })}
      />
      {prefs.enabled && (
        <>
          <TextField
            label="Player name"
            hint="Shown on your other devices."
            maxLength={64}
            value={shown}
            onChange={(e) => rename(e.target.value)}
            onBlur={saveName}
            onKeyDown={(e) => {
              if (e.key === "Enter") saveName();
            }}
          />
          <Checkbox
            label="Share with other accounts"
            hint="Everyone signed in to this server can see the queue, control playback and change this player’s output and sound. Alarms and saved queues stay private."
            checked={prefs.shared}
            disabled={busy}
            onChange={(e) => update({ shared: e.target.checked })}
          />
        </>
      )}
      {error && <Problem message={error} />}
    </Glass>
  );
}

/** Settings → Playback: what happens when the queue runs out. */
export function QueueEndSetting({ signedIn }: { signedIn: boolean }) {
  const { prefs, error, busy, update } = useConnectSettings();
  if (!prefs) return null;
  return (
    <>
      <SelectField
        label="At the end of the queue"
        value={prefs.endAction}
        disabled={busy}
        hint="When repeat is off. A sleep timer comes first."
        options={[
          { value: "stop", label: "Stop" },
          { value: "restart", label: "Play the queue again" },
          ...(signedIn ? [{ value: "shuffleLibrary", label: "Shuffle the server library" }] : []),
          { value: "radio", label: "Continue with similar music" },
        ]}
        onChange={(e) => {
          const endAction = e.target.value as ConnectSettings["endAction"];
          // Keep the listener's balance from last time.
          update(
            endAction === "radio"
              ? { endAction, discovery: prefs.discovery ?? DEFAULT_DISCOVERY }
              : { endAction },
          );
        }}
      />
      {prefs.endAction === "radio" && (
        <div className="app-queue-end-radio">
          <span className="ta-secondary">
            Balance for new radio:{" "}
            {discoveryText(prefs.discovery ?? DEFAULT_DISCOVERY).toLowerCase()}
          </span>
          <DiscoverySlider
            label="Balance for new radio"
            value={prefs.discovery ?? DEFAULT_DISCOVERY}
            disabled={busy}
            onCommit={(discovery) => update({ discovery })}
          />
        </div>
      )}
      {error && <Problem message={error} />}
    </>
  );
}

// Shared by the Connect screens -----------------------------------------------------

/** The players, saved queue and alarms, refreshed every 5 s while a Connect screen is open. */
function useDirectory() {
  const [data, setData] = useState<Directory | null>(null);
  const [failure, setFailure] = useState("");
  const version = useRef(0);
  const refresh = useCallback(async () => {
    const v = ++version.current;
    try {
      const result = await connect.list();
      if (v === version.current) {
        setData(result);
        setFailure("");
      }
    } catch (e) {
      if (v === version.current) setFailure(errorText(e));
    }
  }, []);
  useEffect(() => {
    const first = setTimeout(() => void refresh(), 0);
    const timer = setInterval(() => {
      if (!document.hidden) void refresh();
    }, 5000);
    return () => {
      clearTimeout(first);
      clearInterval(timer);
    };
  }, [refresh]);
  return { data, failure, refresh };
}

type Run = (job: () => Promise<unknown>) => void;

/** Runs one action at a time, then refreshes; the error stays until the next action. */
function useRunner(route: CastRoute, refresh: () => Promise<void>) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const run: Run = (job) => {
    if (pending || route.busy) return;
    setPending(true);
    setError("");
    void job()
      .then(
        () => refresh(),
        (e: unknown) => setError(errorText(e)),
      )
      .finally(() => setPending(false));
  };
  return { run, error, disabled: pending || route.busy };
}

const targetOf = (p: Peer): ConnectTarget => ({
  kind: "connect",
  id: p.id,
  device: { id: p.id, name: p.name },
});

/** Players listed by the server are online; paused counts as available. */
const statusOf = (p: Peer): ReceiverStatus => (p.state === "playing" ? "playing" : "available");

function peerText(p: Peer) {
  return [
    p.state === "paused" ? "Paused" : null,
    isSendspinGroup(p.id)
      ? "Sendspin"
      : (p.outputs.find((o) => o.id === p.output)?.name ?? "No output"),
    p.mine ? null : "Shared",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Only server queues can move, and only from this device or the player being controlled. */
function canMove(route: CastRoute) {
  const active = route.target?.kind === "connect";
  return (
    (!route.target || active) &&
    route.connect.tracks.length > 0 &&
    route.connect.tracks.every((t) => t.id > 0)
  );
}

/** A synchronized group plays library files only: no streams or generated sound. */
function canMoveTo(route: CastRoute, peer: Peer) {
  if (!canMove(route)) return false;
  return isSendspinGroup(peer.id)
    ? route.connect.tracks.every((t) => !t.provider && !t.ambient)
    : peer.outputs.length > 0;
}

// Playing elsewhere -----------------------------------------------------------------

/**
 * Which of your other players just started playing. `before` holds the ids that were playing
 * at the last check; a player is offered again only after it stopped or paused in between.
 */
export function startedElsewhere(before: Set<string>, players: Peer[]) {
  const playing = new Set(
    players.filter((p) => p.mine && !p.here && p.state === "playing").map((p) => p.id),
  );
  return { playing, prompt: players.filter((p) => playing.has(p.id) && !before.has(p.id)) };
}

/**
 * Offers to control one of your other players when it starts playing, while this device is
 * neither playing nor controlling anything. Checks every 15 s while the app is in view.
 */
export function useConnectPrompt(route: CastRoute, enabled: boolean, playingHere: boolean) {
  const notices = useNoticeStore();
  const seen = useRef(new Set<string>());
  const quiet = !route.target && !playingHere;
  const latest = useRef({ route, quiet });
  useEffect(() => {
    latest.current = { route, quiet };
  });
  useEffect(() => {
    if (!enabled || !notices) return;
    let live = true;
    const check = () => {
      if (document.hidden) return;
      connect.list().then(
        (d) => {
          if (!live) return;
          const { playing, prompt } = startedElsewhere(seen.current, d.players);
          seen.current = playing;
          const { route: r, quiet: q } = latest.current;
          if (!q) return;
          for (const p of prompt) {
            const id = `connect-playing-${p.id}`;
            notices.show({
              id,
              message: `Playing on ${p.name}`,
              seconds: 12,
              action: {
                label: "Control",
                onSelect: () => {
                  notices.dismiss(id);
                  void r.choose(targetOf(p));
                },
              },
            });
          }
        },
        () => undefined,
      );
    };
    const first = setTimeout(check, 1500);
    const timer = setInterval(check, 15_000);
    return () => {
      live = false;
      clearTimeout(first);
      clearInterval(timer);
    };
  }, [enabled, notices]);
}

// Connect screen ----------------------------------------------------------------------

/** Output → Tonearm Connect: other players, the saved queue and music alarms. */
export function ConnectScreen({
  route,
  narrow,
  onOpen,
  serverUrl,
  rooms,
}: {
  route: CastRoute;
  narrow: boolean;
  onOpen: (id: string) => void;
  /** The server's address while it can be reached. */
  serverUrl?: string | undefined;
  /** Shared listening, when signed in and online. */
  rooms?: ReactNode;
}) {
  const { data, failure, refresh } = useDirectory();
  const { run, error, disabled } = useRunner(route, refresh);
  const [alarm, setAlarm] = useState(false);
  const activeId = route.target?.kind === "connect" ? route.target.id : null;
  const players = data?.players.filter((p) => !p.here) ?? [];
  const resume = data?.resume;
  return (
    <>
      <ViewTitle title="Tonearm Connect" />
      <p className="ta-secondary app-measure">
        Play on your other phones and computers, or control what they play. They need Tonearm
        Connect turned on in Settings.
      </p>
      {(error || failure || route.connect.error) && (
        <Problem message={error || failure || route.connect.error || ""} />
      )}
      {data && players.length === 0 && <p className="ta-tertiary">No other players are online.</p>}
      {players.length > 0 && (
        <ul className="app-devices" aria-label="Players">
          {players.map((p) => (
            <li key={p.id}>
              <button
                type="button"
                className="app-device"
                aria-current={p.id === activeId || undefined}
                onClick={() => onOpen(p.id)}
              >
                <MonitorSpeaker size={18} aria-hidden="true" />
                <span className="app-device__text">
                  <span>{p.name}</span>
                  <span className="ta-tertiary">{peerText(p)}</span>
                </span>
                {p.id === activeId && <span className="app-device__selected">Connected</span>}
                <ReceiverStatusBadge status={statusOf(p)} />
                <ChevronRight size={16} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      {route.hasDeviceQueue && (
        <p className="ta-secondary app-measure">
          Music on this device can’t move to another player. Only server queues can.
        </p>
      )}
      {serverUrl && <ManagePlayers serverUrl={serverUrl} narrow={narrow} onOpen={onOpen} />}
      {rooms}
      {resume && !route.target && (
        <section className="app-connect-group" aria-labelledby="saved-queue-title">
          <h2 id="saved-queue-title" className="ta-title">
            Saved queue
          </h2>
          <SavedQueue key={resume.queue.ids[resume.queue.index]} resume={resume} />
          <div className="app-receiver-actions">
            <Button
              variant="primary"
              disabled={disabled}
              onClick={() => run(() => route.connect.playHere(resume.queue))}
            >
              Resume here
            </Button>
            <Button
              variant="ghost"
              disabled={disabled}
              onClick={() => run(() => connect.remove(null))}
            >
              Forget
            </Button>
          </div>
        </section>
      )}
      {data && (
        <section className="app-connect-group" aria-labelledby="alarms-title">
          <h2 id="alarms-title" className="ta-title">
            Alarms
          </h2>
          {data.schedules.length === 0 && (
            <p className="ta-tertiary">Start music on a player at a set time.</p>
          )}
          {data.schedules.length > 0 && (
            <ul className="app-connect-alarms" aria-label="Alarms">
              {data.schedules.map((a) => (
                <li key={a.id}>
                  <span className="app-device__text">
                    <span>{a.name}</span>
                    {a.atMs !== null && (
                      <span className="ta-secondary">
                        {new Date(a.atMs).toLocaleString(undefined, {
                          weekday: "short",
                          day: "numeric",
                          month: "short",
                          hour: "numeric",
                          minute: "2-digit",
                        })}
                        {a.daily && " · Every day"}
                      </span>
                    )}
                    <span className="ta-tertiary">
                      {a.player} · {a.output}
                    </span>
                    {a.result && <span className="ta-tertiary">{a.result}</span>}
                  </span>
                  <Button
                    variant="ghost"
                    disabled={disabled}
                    onClick={() => run(() => connect.remove(a.id))}
                  >
                    {a.atMs !== null ? "Cancel alarm" : "Remove"}
                  </Button>
                </li>
              ))}
            </ul>
          )}
          <div className="app-receiver-actions">
            <Button disabled={disabled} onClick={() => setAlarm(true)}>
              New alarm
            </Button>
          </div>
        </section>
      )}
      <Dialog
        open={alarm}
        onClose={() => setAlarm(false)}
        title="New alarm"
        variant={narrow ? "sheet" : "dialog"}
      >
        {alarm && data && (
          <AlarmForm
            players={data.players}
            tracks={route.connect.tracks}
            index={route.connect.index}
            disabled={disabled}
            onCancel={() => setAlarm(false)}
            onSubmit={(v) =>
              run(async () => {
                await connect.schedule(v);
                setAlarm(false);
              })
            }
          />
        )}
      </Dialog>
    </>
  );
}

function SavedQueue({ resume }: { resume: NonNullable<Directory["resume"]> }) {
  const [title, setTitle] = useState("");
  const { queue: q } = resume;
  const id = q.ids[q.index];
  useEffect(() => {
    let live = true;
    void server.get<Track>(`tracks/${id}`).then(
      (t) => {
        if (live) setTitle(t.title);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [id]);
  return (
    <p className="app-device__text">
      <span>{title || "Your last queue"}</span>
      <span className="ta-tertiary">
        Track {q.index + 1} of {q.ids.length} at {clock(q.positionMs)} · saved{" "}
        {ago(resume.savedAt).toLowerCase()}
      </span>
    </p>
  );
}

// Alarm form ------------------------------------------------------------------------------

export const DAYS = 7;
export const HOURS = Array.from({ length: 24 }, (_, h) => h);
export const MINUTES = Array.from({ length: 12 }, (_, i) => i * 5);

/** Midnight `offset` days from today, local time. */
function day(offset: number, now = new Date()) {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() + offset);
}

export function dayLabel(offset: number, now: Date) {
  if (offset === 0) return "Today";
  if (offset === 1) return "Tomorrow";
  return day(offset, now).toLocaleDateString(undefined, {
    weekday: "long",
    day: "numeric",
    month: "short",
  });
}

export const hourLabel = (h: number) =>
  new Date(2000, 0, 1, h).toLocaleTimeString(undefined, { hour: "numeric" });

/** When the alarm starts, in Unix ms. */
export function alarmTime(offset: number, hour: number, minute: number, now = new Date()) {
  const d = day(offset, now);
  d.setHours(hour, minute);
  return d.getTime();
}

function AlarmForm({
  players,
  tracks,
  index,
  disabled,
  onCancel,
  onSubmit,
}: {
  players: Peer[];
  tracks: Track[];
  index: number;
  disabled: boolean;
  onCancel: () => void;
  onSubmit: (v: Schedule) => void;
}) {
  const formId = useId();
  // Keep the chosen music and player while discovery and playback move on.
  const targets = players.filter((p) => p.mine && p.outputs.length);
  const preferred = (peer?: Peer) =>
    peer?.outputs.find((o) => o.id === peer.output)?.id ?? peer?.outputs[0]?.id ?? "";
  const [player, setPlayer] = useState(() => targets[0]?.id ?? "");
  const [output, setOutput] = useState(() => preferred(targets[0]));
  const [offset, setOffset] = useState(1);
  const [hour, setHour] = useState(7);
  const [minute, setMinute] = useState(0);
  const [daily, setDaily] = useState(false);
  const [music, setMusic] = useState("current");
  const [current] = useState(() => tracks[index]);
  const [queue] = useState(tracks);
  // "Today" and the earliest time move on while the form is open.
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(t);
  }, []);
  const target = targets.find((t) => t.id === player);
  if (!target)
    return (
      <p className="ta-secondary">
        Turn on Tonearm Connect on a player you own, and keep it online with an audio output.
      </p>
    );
  if (!current || current.id <= 0)
    return <p className="ta-secondary">Play a track from the server to use it for an alarm.</p>;
  const songs = music === "current" ? [current] : queue;
  const name = music === "current" ? current.title : `${queue[0]?.title} · ${queue.length} tracks`;
  const atMs = alarmTime(offset, hour, minute, new Date(now));
  const past = atMs <= now;
  return (
    <form
      id={formId}
      className="app-connect-form"
      onSubmit={(e) => {
        e.preventDefault();
        onSubmit({ player: target.id, output, name, ids: songs.map((t) => t.id), atMs, daily });
      }}
    >
      <SelectField
        label="Music"
        options={[
          { value: "current", label: current.title },
          ...(queue.length > 1 && queue.every((t) => t.id > 0)
            ? [{ value: "queue", label: `The whole queue · ${queue.length} tracks` }]
            : []),
        ]}
        value={music}
        onChange={(e) => setMusic(e.target.value)}
      />
      <SelectField
        label="Player"
        options={options(targets)}
        value={target.id}
        onChange={(e) => {
          setPlayer(e.target.value);
          setOutput(preferred(targets.find((p) => p.id === e.target.value)));
        }}
      />
      <SelectField
        label="Output"
        options={options(target.outputs)}
        value={output}
        onChange={(e) => setOutput(e.target.value)}
      />
      <SelectField
        label="Day"
        options={Array.from({ length: DAYS }, (_, i) => ({
          value: String(i),
          label: dayLabel(i, new Date(now)),
        }))}
        value={String(offset)}
        onChange={(e) => setOffset(Number(e.target.value))}
      />
      <div className="app-connect-time">
        <SelectField
          label="Hour"
          options={HOURS.map((h) => ({ value: String(h), label: hourLabel(h) }))}
          value={String(hour)}
          onChange={(e) => setHour(Number(e.target.value))}
        />
        <SelectField
          label="Minute"
          options={MINUTES.map((m) => ({ value: String(m), label: String(m).padStart(2, "0") }))}
          value={String(minute)}
          onChange={(e) => setMinute(Number(e.target.value))}
        />
      </div>
      {past && <p className="ta-secondary">Choose a time later than now.</p>}
      <Checkbox
        label="Repeat every day"
        checked={daily}
        onChange={(e) => setDaily(e.target.checked)}
      />
      <p className="ta-tertiary">
        The music starts at the player’s current volume. Keep Tonearm running there; if the player
        or output isn’t available, the alarm is skipped.
      </p>
      <div className="app-receiver-actions">
        <Button
          type="submit"
          variant="primary"
          disabled={disabled || past || !target.outputs.some((o) => o.id === output)}
        >
          Set alarm
        </Button>
        <Button type="button" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

// Player screen -------------------------------------------------------------------------

/** Tonearm Connect → a player: control it, move music to it, and its output and sound. */
export function ConnectPlayerScreen({
  id,
  route,
  volume,
}: {
  id: string;
  route: CastRoute;
  /** The volume of whatever is playing; a connected group shows it here too. */
  volume?: VolumeModel | null;
}) {
  const { data, failure, refresh } = useDirectory();
  const { run, error, disabled } = useRunner(route, refresh);
  const peer = data?.players.find((p) => p.id === id);
  const active = route.target?.kind === "connect" && route.target.id === id;
  if (!data && !failure) return <Head label="Tonearm Connect" title="Player" />;
  if (!peer)
    return (
      <>
        <Head label="Tonearm Connect" title="Player" />
        <Problem message={failure || "This player isn’t online any more."} />
      </>
    );
  const target = targetOf(peer);
  const movable = canMoveTo(route, peer);
  const group = isSendspinGroup(peer.id);
  return (
    <>
      <Head label="Tonearm Connect" title={peer.name}>
        <p className="app-receiver-meta">
          <ReceiverStatusBadge status={statusOf(peer)} />
          {active && <span className="app-device__selected">Connected</span>}
          <span className="ta-tertiary">{peerText(peer)}</span>
        </p>
      </Head>
      <p className="ta-secondary app-measure">
        {active
          ? "The player bar, queue and Signal Path follow this player. Disconnecting leaves it playing."
          : "Connect to control what this player plays, or move your queue to it."}
      </p>
      {(error || route.connect.error) && <Problem message={error || route.connect.error || ""} />}
      <div className="app-receiver-actions">
        {active ? (
          <>
            {canMove(route) && (
              <Button
                variant="primary"
                disabled={disabled}
                onClick={() => run(() => route.connect.playHere())}
              >
                Move here
              </Button>
            )}
            <Button variant="ghost" disabled={disabled} onClick={() => run(route.leave)}>
              Disconnect
            </Button>
          </>
        ) : (
          <>
            <Button
              variant="primary"
              disabled={disabled}
              onClick={() => run(() => route.choose(target))}
            >
              Connect
            </Button>
            {movable && (
              <Button
                variant="ghost"
                disabled={disabled}
                onClick={() => run(() => route.connect.move(target))}
              >
                Move my queue here
              </Button>
            )}
          </>
        )}
      </div>
      {active && group && volume && (
        <PlayerLevel
          caption="Group volume"
          label="Group volume"
          name={`group ${peer.name}`}
          level={volume.level}
          muted={volume.muted}
          disabled={volume.disabled}
          onLevel={volume.onLevel}
          onMuted={volume.onMuted}
        />
      )}
      {group && <GroupMembers groupId={peer.id} />}
      {active && !group && !isBrowserPlayer(peer.id) && (
        <RemoteSound route={route} run={run} disabled={disabled} />
      )}
    </>
  );
}

function RemoteSound({ route, run, disabled }: { route: CastRoute; run: Run; disabled: boolean }) {
  const details = route.connect.details;
  if (!details) return null;
  const { sound, output } = details;
  const outputName = details.outputs.find((o) => o.id === output)?.name;
  const change = (next: OutputSound) =>
    run(() => route.connect.adjust({ type: "sound", output, sound: next }));
  return (
    <fieldset className="app-receiver-remote app-connect-remote" disabled={disabled}>
      <SelectField
        label="Output"
        options={[
          ...(outputName ? [] : [{ value: output, label: "Choose an output" }]),
          ...options(details.outputs),
        ]}
        value={output}
        onChange={(e) => run(() => route.connect.adjust({ type: "output", id: e.target.value }))}
      />
      {outputName && (
        <SoundCard
          outputName={outputName}
          builtins={[]}
          presets={details.presets}
          value={sound}
          onChange={(v) => change({ ...v, bypass: v.preset === sound.preset ? v.bypass : false })}
          onBypass={(bypass) => change({ ...sound, bypass })}
          modified={(sound.preset !== null && !sound.bypass) || sound.crossfeed !== "off"}
        />
      )}
    </fieldset>
  );
}
