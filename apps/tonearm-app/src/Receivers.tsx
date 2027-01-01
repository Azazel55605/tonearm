/** Receivers: Chromecast and UPnP / DLNA devices this app plays on or controls. */
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { ChannelSetting } from "./SoundSettings";
import { ChevronRight } from "lucide-react";
import {
  Button,
  DeviceDrawing,
  deviceKind,
  Dialog,
  ReceiverAddress,
  ReceiverControls,
  type RoomAction,
  type UpnpInfo,
  ReceiverStatusBadge,
  Slider,
  protocolName,
  receiverRank,
  type Receiver,
  type ReceiverStatus,
  type SavedReceiver,
  LightControls,
  type LightingApi,
} from "@tonearm/design";
import { cast, type Target } from "./castBridge";
import { errorText, lighting } from "./bridge";
import { Head, Problem } from "./screens";
import { ViewTitle } from "./Views";
import { type CastRoute } from "./useCastPlayer";

export interface ReceiverEntry {
  info?: UpnpInfo | undefined;
  target: Exclude<Target, { kind: "connect" }>;
  status: ReceiverStatus;
  /** False until the first check finished, so "unknown" reads as "Checking…". */
  checked: boolean;
  /** When it last answered a check (Unix ms). */
  lastSeen: number | null;
  /** This app plays on or controls it right now. */
  connected: boolean;
  source: "server" | "app";
}

/** Saved receivers are refreshed this often while a receiver screen is open. */
const SAVED_EVERY_MS = 6_000;
/** Receivers this app found are checked this often while a receiver screen is open. */
const CHECK_EVERY_MS = 15_000;

type Checked = { info?: UpnpInfo | undefined; status: ReceiverStatus; lastSeen: number | null };

const sameTarget = (a: Target | null, b: Target) =>
  !!a &&
  a.kind === b.kind &&
  (a.kind === "shared" && b.kind === "shared" ? a.id === b.id : a.device.id === b.device.id);

/** Orders receivers: the connected one, then playing, available, in use, unknown, offline. */
export function sortReceivers(entries: ReceiverEntry[]): ReceiverEntry[] {
  return entries
    .slice()
    .sort(
      (a, b) =>
        Number(b.connected) - Number(a.connected) ||
        receiverRank(a.status) - receiverRank(b.status) ||
        a.target.device.name.localeCompare(b.target.device.name),
    );
}

/**
 * Server receivers (with the server's status) and the ones this app found
 * (checked by this app). Polls only while `watching`.
 */
export function useReceivers(
  route: CastRoute,
  watching: boolean,
  serverAvailable = true,
  browsingDevice = false,
) {
  const [saved, setSaved] = useState<SavedReceiver[] | null>(null);
  const [found, setFound] = useState<Receiver[]>([]);
  const [checks, setChecks] = useState<Map<string, Checked>>(new Map());
  const [error, setError] = useState<string | null>(null);
  const [scanning, setScanning] = useState(false);
  const foundRef = useRef(found);
  const savedRevision = useRef(0);
  useEffect(() => {
    foundRef.current = found;
  }, [found]);

  const checkFound = useCallback(async (devices: Receiver[]) => {
    await Promise.all(
      devices.map(async (device) => {
        const [found, info] = await cast.check(device).catch(() => ["offline", null] as const);
        setChecks((m) => {
          const next = new Map(m);
          const lastSeen = found === "offline" ? (m.get(device.id)?.lastSeen ?? null) : Date.now();
          next.set(device.id, { status: found, lastSeen, info: info ?? undefined });
          return next;
        });
      }),
    );
  }, []);

  useEffect(() => {
    if (!watching) return;
    let live = true;
    const load = () => {
      if (!serverAvailable) return;
      const revision = savedRevision.current;
      void cast.saved().then(
        (list) => {
          if (live && revision === savedRevision.current) {
            setSaved(list);
            setError(null);
          }
        },
        (e: unknown) => {
          if (live && revision === savedRevision.current) setError(errorText(e));
        },
      );
    };
    load();
    void checkFound(foundRef.current);
    // Nobody sees a hidden window, so it stops asking and catches up when it's shown again.
    const check = () => void checkFound(foundRef.current);
    const savedTimer = setInterval(() => !document.hidden && load(), SAVED_EVERY_MS);
    const checkTimer = setInterval(() => !document.hidden && check(), CHECK_EVERY_MS);
    const shown = () => {
      if (document.hidden) return;
      load();
      check();
    };
    document.addEventListener("visibilitychange", shown);
    return () => {
      live = false;
      clearInterval(savedTimer);
      clearInterval(checkTimer);
      document.removeEventListener("visibilitychange", shown);
    };
  }, [watching, checkFound, serverAvailable]);

  const add = (devices: Receiver[]) => {
    setFound((list) => [...list.filter((d) => !devices.some((n) => n.id === d.id)), ...devices]);
    void checkFound(devices);
  };

  const scan = async () => {
    setScanning(true);
    setError(null);
    try {
      add(await cast.discover());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setScanning(false);
    }
  };

  /** Checks one receiver now. */
  const check = async (entry: ReceiverEntry) => {
    const t = entry.target;
    if (t.kind === "shared") {
      const fresh = await cast.checkSaved(t.id);
      setSaved((list) => list?.map((s) => (s.id === fresh.id ? fresh : s)) ?? list);
    } else {
      await checkFound([t.device]);
    }
  };

  const save = async (device: Receiver) => {
    const receiver = await cast.save(device);
    // An in-flight poll may have read the registry just before this save.
    savedRevision.current++;
    setSaved((list) => [...(list ?? []).filter((s) => s.id !== receiver.id), receiver]);
  };
  const isSaved = (device: Receiver) =>
    (saved ?? []).some(
      (s) =>
        s.device.id === device.id ||
        (s.device.protocol === device.protocol && s.device.address === device.address),
    );
  const target = route.target;
  const entries: ReceiverEntry[] = [
    ...(serverAvailable ? (saved ?? []) : []).map((s): ReceiverEntry => {
      const t: Target = { kind: "shared", id: s.id, device: s.device };
      return {
        target: t,
        info: s.info,
        status: s.status,
        checked: s.checkedAt !== null || s.status !== "unknown",
        lastSeen: s.lastSeen,
        connected: sameTarget(target, t),
        source: "server",
      };
    }),
    ...found
      .filter((d) => browsingDevice || route.hasDeviceQueue || !serverAvailable || !isSaved(d))
      .map((device): ReceiverEntry => {
        const t: Target = { kind: "direct", device };
        const connected = sameTarget(target, t);
        const c = checks.get(device.id);
        return {
          target: t,
          info: c?.info,
          status: connected ? "playing" : (c?.status ?? "unknown"),
          checked: connected || !!c,
          lastSeen: c?.lastSeen ?? null,
          connected,
          source: "app",
        };
      }),
  ];
  // The receiver in use stays listed even if a scan no longer finds it.
  if (target?.kind === "direct" && !entries.some((e) => sameTarget(target, e.target))) {
    entries.push({
      target,
      status: "playing",
      checked: true,
      lastSeen: null,
      connected: true,
      source: "app",
    });
  }

  const room = async (entry: ReceiverEntry, action: RoomAction) => {
    const t = entry.target;
    if (t.kind === "shared") {
      const fresh = await cast.room(t.id, action);
      savedRevision.current++;
      setSaved((list) => list?.map((s) => (s.id === fresh.id ? fresh : s)) ?? list);
      if (action.type === "join" || action.type === "leave") {
        setSaved(await cast.saved());
      }
    } else {
      const info = await cast.directRoom(t.device, action);
      setChecks((m) =>
        new Map(m).set(t.device.id, { info, status: entry.status, lastSeen: Date.now() }),
      );
      if (action.type === "join" || action.type === "leave") void checkFound(foundRef.current);
    }
  };

  return {
    room,
    entries: sortReceivers(entries),
    loaded: !serverAvailable || saved !== null,
    error,
    scanning,
    scan,
    add,
    check,
    save,
    isSaved,
  };
}

export type Receivers = ReturnType<typeof useReceivers>;

const sourceText = (e: ReceiverEntry) =>
  [
    e.info?.sonos ? "Sonos" : protocolName(e.target.device.protocol),
    e.source === "server" ? "Via server" : "From this app",
    e.info?.sonos?.members.length && e.info.sonos.members.length > 1
      ? e.info.sonos.members.join(" + ")
      : null,
  ]
    .filter(Boolean)
    .join(" · ");

export const receiverKey = (t: Target) =>
  t.kind === "shared" ? `shared:${t.id}` : `direct:${t.device.id}`;

export function ReceiversScreen({
  receivers,
  onOpen,
  canManage,
}: {
  receivers: Receivers;
  onOpen: (entry: ReceiverEntry) => void;
  canManage: boolean;
}) {
  const [manual, setManual] = useState(false);
  const [adding, setAdding] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [saving, setSaving] = useState<string | null>(null);
  const { entries, loaded, scanning } = receivers;
  const error = actionError ?? receivers.error;
  const save = async (device: Receiver) => {
    setSaving(device.id);
    setActionError(null);
    try {
      await receivers.save(device);
    } catch (e) {
      setActionError(errorText(e));
    } finally {
      setSaving(null);
    }
  };
  return (
    <>
      <ViewTitle title="Receivers" />
      <p className="ta-secondary app-measure">
        Receivers play on their own. Choose one to play there, or to control what it&apos;s playing.
      </p>
      {error && <Problem message={error} />}
      {loaded && entries.length === 0 && (
        <p className="ta-tertiary">Add a receiver in the server admin, or scan this network.</p>
      )}
      <ul className="app-devices" aria-label="Receivers">
        {entries.map((e) => (
          <li className="app-receiver-row" key={receiverKey(e.target)}>
            <button
              type="button"
              className="app-device app-receiver"
              data-offline={e.status === "offline" || undefined}
              aria-current={e.connected || undefined}
              onClick={() => onOpen(e)}
            >
              <DeviceDrawing kind={deviceKind(e.target.device.name)} active={e.connected} />
              <span className="app-device__text">
                <span>{e.target.device.name}</span>
                <span className="ta-tertiary">{sourceText(e)}</span>
              </span>
              {e.connected && <span className="app-device__selected">Connected</span>}
              <ReceiverStatusBadge status={e.status} checked={e.checked} />
              <ChevronRight size={16} aria-hidden="true" />
            </button>
            {canManage && loaded && e.source === "app" && !receivers.isSaved(e.target.device) && (
              <Button
                variant="ghost"
                disabled={saving !== null}
                aria-label={`Save ${e.target.device.name} to server`}
                onClick={() => void save(e.target.device)}
              >
                {saving === e.target.device.id ? "Saving…" : "Save to server"}
              </Button>
            )}
          </li>
        ))}
      </ul>
      <div className="app-receiver-find">
        <Button
          disabled={scanning}
          onClick={() => {
            setActionError(null);
            void receivers.scan();
          }}
        >
          {scanning ? "Scanning…" : "Scan this network"}
        </Button>
        <Button onClick={() => setManual(!manual)} aria-expanded={manual}>
          Enter address
        </Button>
      </div>
      {manual && (
        <ReceiverAddress
          label="Add receiver"
          disabled={adding}
          onSubmit={async (protocol, address) => {
            setAdding(true);
            setActionError(null);
            try {
              receivers.add([await cast.probe(protocol, address)]);
              setManual(false);
            } catch (e) {
              setActionError(errorText(e));
            } finally {
              setAdding(false);
            }
          }}
        />
      )}
    </>
  );
}

function lastSeenText(ms: number | null): string {
  if (ms === null) return "Not seen since this app started.";
  const minutes = Math.round((Date.now() - ms) / 60_000);
  if (minutes < 1) return "Last seen less than a minute ago.";
  if (minutes < 60) return `Last seen ${minutes} min ago.`;
  return `Last seen at ${new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}.`;
}

/** Applies volume changes once the slider settles, not on every step. */
function VolumeControl({ route }: { route: CastRoute }) {
  const [level, setLevel] = useState<number | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  if (route.volume === null && level === null) {
    return <p className="ta-tertiary">This receiver doesn&apos;t report its volume.</p>;
  }
  const value = level ?? route.volume ?? 0;
  return (
    <div className="app-receiver-volume">
      <Slider
        label="Receiver volume"
        value={value}
        max={100}
        valueText={`${value}%`}
        onChange={(v) => {
          setLevel(v);
          clearTimeout(timer.current);
          timer.current = setTimeout(() => {
            route.setVolume(v);
            setLevel(null);
          }, 250);
        }}
      />
      <span className="ta-data ta-secondary">{value}%</span>
    </div>
  );
}

export function ReceiverPage({
  entry,
  route,
  receivers,
  queue,
  nowPlaying,
  onChosen,
  serverLights,
}: {
  entry: ReceiverEntry;
  route: CastRoute;
  receivers: Receivers;
  /** The queue view, shown while connected (edits go to the receiver). */
  queue: ReactNode;
  /** "Title · Artist" of what's playing, shown while connected. */
  nowPlaying: string | null;
  onChosen?: () => void;
  /** The server's lights, for admins; shared receivers show theirs. */
  serverLights?: LightingApi | null;
}) {
  const [error, setError] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const name = entry.target.device.name;
  const run = async (f: () => Promise<void> | void) => {
    setWorking(true);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setWorking(false);
    }
  };
  const room = entry.info?.sonos;
  const peers = entry.info
    ? receivers.entries.filter((e) => e.source === entry.source && e.info?.sonos)
    : [];
  const member = room && room.id !== room.coordinator;
  const coordinator = member
    ? peers.find((e) => e.info?.sonos?.id === room.coordinator)
    : undefined;
  const output = coordinator ?? entry;
  const connect = () =>
    run(async () => {
      await route.choose(output.target);
      onChosen?.();
    });
  const disabled = working || route.busy;

  let action: ReactNode;
  if (entry.connected) {
    action = (
      <>
        <Button variant="primary" disabled={disabled} onClick={() => void run(route.stop)}>
          Stop playback
        </Button>
        <Button variant="ghost" disabled={disabled} onClick={() => void run(route.leave)}>
          Disconnect
        </Button>
      </>
    );
  } else if (entry.status === "offline" || output.status === "offline") {
    const offline = entry.status === "offline" ? entry : output;
    action = (
      <Button disabled={disabled} onClick={() => void run(() => receivers.check(offline))}>
        {working ? "Checking…" : "Check again"}
      </Button>
    );
  } else if (member && !coordinator) {
    action = <Button disabled>Choose the Sonos group coordinator</Button>;
  } else if (
    entry.target.kind === "shared" &&
    route.hasDeviceQueue &&
    output.status !== "playing"
  ) {
    action = <Button disabled>Choose a receiver on this network</Button>;
  } else if (output.status === "playing") {
    action = (
      <Button variant="primary" disabled={disabled} onClick={() => void connect()}>
        Join
      </Button>
    );
  } else if (output.status === "busy") {
    action = (
      <Button variant="primary" disabled={disabled} onClick={() => setConfirm(true)}>
        Take over
      </Button>
    );
  } else {
    action = (
      <Button variant="primary" disabled={disabled} onClick={() => void connect()}>
        Play here
      </Button>
    );
  }

  return (
    <>
      <Head label="Receiver" title={name}>
        <p className="app-receiver-meta">
          <ReceiverStatusBadge status={entry.status} checked={entry.checked} />
          <span className="ta-tertiary">{sourceText(entry)}</span>
        </p>
      </Head>
      <p className="ta-secondary app-measure">
        {entry.source === "server"
          ? "The server plays to this receiver, so playback carries on when you close the app and other listeners can join."
          : "This app streams to this receiver, so playback stops when you close the app."}
      </p>
      {entry.status === "offline" && !entry.connected && (
        <p className="ta-secondary">{lastSeenText(entry.lastSeen)}</p>
      )}
      {error && <Problem message={error} />}
      <div className="app-receiver-actions">{action}</div>
      {entry.target.kind === "direct" &&
        entry.target.device.protocol === "upnp" &&
        !entry.info?.sonos && <ChannelSetting outputId={receiverKey(entry.target)} receiver />}
      {entry.info && (
        <ReceiverControls
          key={entry.target.device.id}
          info={
            entry.connected && route.volumeIsGroup && entry.info.sonos
              ? {
                  ...entry.info,
                  sonos: {
                    ...entry.info.sonos,
                    groupVolume: route.volume ?? entry.info.sonos.groupVolume,
                    groupMuted: route.muted ?? entry.info.sonos.groupMuted,
                  },
                }
              : entry.connected && !route.volumeIsGroup
                ? {
                    ...entry.info,
                    volume: route.volume ?? entry.info.volume,
                    muted: route.muted ?? entry.info.muted,
                  }
                : entry.info
          }
          canJoin={!entry.connected && entry.status === "available"}
          rooms={peers.flatMap((e) =>
            e.status !== "offline" && e.info?.sonos ? [e.info.sonos] : [],
          )}
          disabled={disabled || entry.status === "offline"}
          onAction={(a) => void run(() => receivers.room(entry, a))}
        />
      )}
      {entry.target.kind === "shared" && serverLights ? (
        <LightControls api={serverLights} targets={[`receiver:${entry.target.id}`]} />
      ) : entry.target.kind === "direct" ? (
        <LightControls api={lighting} targets={["direct", `direct:${entry.target.device.id}`]} />
      ) : null}
      {entry.connected && (
        <section className="app-receiver-remote" aria-label={`Playing on ${name}`}>
          {nowPlaying && (
            <p>
              <span className="ta-label">Now playing</span>
              <br />
              {nowPlaying}
            </p>
          )}
          {entry.info?.volume == null && <VolumeControl route={route} />}
          <h2 className="ta-title">Queue</h2>
          {queue}
        </section>
      )}
      <Dialog
        open={confirm}
        onClose={() => setConfirm(false)}
        title={`Take over ${name}?`}
        actions={
          <>
            <Button onClick={() => setConfirm(false)}>Cancel</Button>
            <Button
              variant="primary"
              onClick={() => {
                setConfirm(false);
                void connect();
              }}
            >
              Take over
            </Button>
          </>
        }
      >
        <p>This stops what is playing on {name} and plays your queue there.</p>
      </Dialog>
    </>
  );
}
