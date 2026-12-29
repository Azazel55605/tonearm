/**
 * Synchronized players (Sendspin speakers and paired browsers): the groups and their members,
 * and pairing a browser. Shared by the app and the server admin, which pass their own API.
 */
import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import { AppWindow, ChevronDown, Speaker } from "lucide-react";
import type {
  KioskCode,
  SendspinAction,
  SendspinDirectory,
  SendspinPlayer,
} from "../types/sendspin";
import type { Crossfade } from "../sound/types";
import { Button } from "./Button";
import { CrossfadeSetting } from "./CrossfadeSetting";
import { Dialog } from "./Dialog";
import { SelectField, TextField } from "./Form";
import { ReceiverStatusBadge } from "./ReceiverStatus";
import { Slider } from "./Slider";

export interface SendspinApi {
  list(): Promise<SendspinDirectory>;
  code(): Promise<KioskCode>;
  change(action: SendspinAction): Promise<unknown>;
}

const message = (e: unknown) =>
  typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong.";

// Data ------------------------------------------------------------------------------

/** The saved players, read again every few seconds while `active` and in view. */
export function useSendspinDirectory(api: SendspinApi, active = true) {
  const [data, setData] = useState<SendspinDirectory | null>(null);
  const [error, setError] = useState<string | null>(null);
  const version = useRef(0);
  const refresh = useCallback(async () => {
    const v = ++version.current;
    try {
      const next = await api.list();
      if (v !== version.current) return;
      setData(next);
      setError(null);
    } catch (e) {
      if (v === version.current) setError(message(e));
    }
  }, [api]);
  const change = useCallback(
    async (action: SendspinAction) => {
      await api.change(action);
      await refresh();
    },
    [api, refresh],
  );
  useEffect(() => {
    if (!active) return;
    const first = setTimeout(() => void refresh(), 0);
    const timer = setInterval(() => {
      if (!document.hidden) void refresh();
    }, 4000);
    return () => {
      clearTimeout(first);
      clearInterval(timer);
    };
  }, [active, refresh]);
  return { data, error, refresh, change };
}

/**
 * A value that moves with the listener's hand and is saved once it settles. Writes go out one
 * at a time, newest last, and the draft stays until the last one is saved. An unfinished
 * change is still saved when the control closes.
 */
export function useSettledDraft<T extends object>(
  saved: T,
  save: (value: T) => Promise<unknown>,
  wait = 250,
) {
  const [draft, setDraft] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const pending = useRef<T | null>(null);
  const sending = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const latest = useRef(save);
  useEffect(() => {
    latest.current = save;
  });
  const flush = useCallback(async () => {
    clearTimeout(timer.current);
    if (sending.current || !pending.current) return;
    sending.current = true;
    try {
      while (pending.current) {
        const value = pending.current;
        pending.current = null;
        await latest.current(value);
      }
    } catch (e) {
      pending.current = null;
      setError(message(e));
    } finally {
      sending.current = false;
      setDraft(null);
    }
  }, []);
  useEffect(() => () => void flush(), [flush]);
  const value = draft ?? saved;
  const change = (patch: Partial<T>) => {
    const next = { ...value, ...patch };
    pending.current = next;
    setDraft(next);
    setError(null);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => void flush(), wait);
  };
  return { value, change, error };
}

export interface SendspinGroup {
  id: string;
  name: string;
  online: boolean;
  players: SendspinPlayer[];
}

/** Players by group, in name order so rows stay put while levels change. */
export function sendspinGroups(players: readonly SendspinPlayer[]): SendspinGroup[] {
  const groups = new Map<string, SendspinGroup>();
  for (const p of players) {
    const group = groups.get(p.groupId) ?? {
      id: p.groupId,
      name: p.groupName,
      online: false,
      players: [],
    };
    group.players.push(p);
    group.online ||= p.online;
    groups.set(p.groupId, group);
  }
  return [...groups.values()].sort(
    (a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id),
  );
}

// Level -----------------------------------------------------------------------------

export interface PlayerLevelProps {
  /** Names the slider, e.g. "Group volume" or "Volume of Office". */
  label: string;
  /** What Mute applies to, e.g. "Office". */
  name: string;
  /** The words before the slider. */
  caption?: string;
  level: number;
  muted?: boolean | undefined;
  disabled?: boolean;
  onLevel: (level: number) => void;
  onMuted?: ((muted: boolean) => void) | undefined;
}

/** One level with its mute button. */
export function PlayerLevel({
  label,
  name,
  caption = "Volume",
  level,
  muted = false,
  disabled,
  onLevel,
  onMuted,
}: PlayerLevelProps) {
  return (
    <div className="ta-room-row ta-sendspin__level">
      <span className="ta-secondary">{caption}</span>
      <Slider
        label={label}
        max={100}
        value={level}
        valueText={muted ? `${level}%, muted` : `${level}%`}
        disabled={disabled}
        onChange={onLevel}
      />
      <span className="ta-data">{level}%</span>
      {onMuted && (
        <Button
          size="sm"
          disabled={disabled}
          aria-label={`${muted ? "Unmute" : "Mute"} ${name}`}
          onClick={() => onMuted(!muted)}
        >
          {muted ? "Unmute" : "Mute"}
        </Button>
      )}
    </div>
  );
}

// Members ---------------------------------------------------------------------------

type Change = (action: SendspinAction) => Promise<void>;

const delayText = (ms: number) => `${ms > 0 ? "+" : ms < 0 ? "−" : ""}${Math.abs(ms)} ms`;

function RenameForm({
  label,
  name,
  disabled,
  onSave,
}: {
  label: string;
  name: string;
  disabled: boolean;
  onSave: (name: string) => void;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const next = (draft ?? name).trim();
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!next || next === name) return;
    onSave(next);
    setDraft(null);
  };
  return (
    <form className="ta-sendspin__rename" onSubmit={submit}>
      <TextField
        label={label}
        value={draft ?? name}
        maxLength={64}
        autoComplete="off"
        onChange={(e) => setDraft(e.target.value)}
      />
      <Button type="submit" disabled={disabled || !next || next === name}>
        Rename
      </Button>
    </form>
  );
}

function ForgetConfirm({
  name,
  disabled,
  onKeep,
  onForget,
}: {
  name: string;
  disabled: boolean;
  onKeep: () => void;
  onForget: () => void;
}) {
  // The Forget button is gone, so the question takes the focus.
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => box.current?.focus(), []);
  return (
    <div
      ref={box}
      tabIndex={-1}
      className="ta-sendspin__confirm"
      role="group"
      aria-label={`Forget ${name}?`}
    >
      <p>Forget {name}? It stops playing and loses access until it’s paired again.</p>
      <div className="ta-sendspin__actions">
        <Button onClick={onKeep}>Keep player</Button>
        <Button variant="primary" disabled={disabled} onClick={onForget}>
          Forget player
        </Button>
      </div>
    </div>
  );
}

function Member({
  player,
  groups,
  alone,
  change,
}: {
  player: SendspinPlayer;
  /** The other groups it can move to. */
  groups: SendspinGroup[];
  alone: boolean;
  change: Change;
}) {
  const { id, name } = player;
  const [open, setOpen] = useState(false);
  const [forgetting, setForgetting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const panel = useId();
  const { volume, muted, delayMs } = player;
  const level = useSettledDraft({ volume, muted, delayMs }, (value) =>
    change({ type: "level", id, ...value }),
  );
  const run = (action: SendspinAction) => {
    setBusy(true);
    setFailure(null);
    void change(action)
      .catch((e: unknown) => setFailure(message(e)))
      .finally(() => setBusy(false));
  };
  const Icon = player.kind === "browser" ? AppWindow : Speaker;
  const error = failure ?? level.error;
  return (
    <li className="ta-sendspin__member">
      <div className="ta-sendspin__head">
        <Icon size={18} aria-hidden="true" />
        <div className="ta-sendspin__name">
          <strong>{name}</strong>
          <span className="ta-secondary">
            {player.kind === "browser" ? "Browser" : "Sendspin"}
            {player.fallback && (
              <span className="ta-sendspin__badge" title="Follows the group approximately">
                Basic playback
              </span>
            )}
          </span>
        </div>
        <ReceiverStatusBadge status={player.online ? "available" : "offline"} />
        <Button
          size="sm"
          variant="ghost"
          icon={<ChevronDown size={16} className="ta-sendspin__chevron" />}
          aria-label={`Adjust ${name}`}
          aria-expanded={open}
          aria-controls={panel}
          onClick={() => {
            setOpen(!open);
            setForgetting(false);
          }}
        >
          Adjust
        </Button>
      </div>
      <PlayerLevel
        label={`Volume of ${name}`}
        name={name}
        level={level.value.volume}
        muted={level.value.muted}
        onLevel={(v) => level.change({ volume: v })}
        onMuted={(m) => level.change({ muted: m })}
      />
      {error && (
        <p className="ta-sendspin__problem" role="alert">
          {error}
        </p>
      )}
      {open && (
        <div id={panel} className="ta-sendspin__panel" role="group" aria-label={`Adjust ${name}`}>
          <div>
            <div className="ta-room-row ta-sendspin__level">
              <span className="ta-secondary">Delay</span>
              <Slider
                label={`Delay of ${name}`}
                min={-500}
                max={500}
                step={5}
                value={level.value.delayMs}
                valueText={delayText(level.value.delayMs)}
                onChange={(v) => level.change({ delayMs: v })}
              />
              <span className="ta-data">{delayText(level.value.delayMs)}</span>
              <Button
                size="sm"
                aria-label={`Reset the delay of ${name}`}
                disabled={level.value.delayMs === 0}
                onClick={() => level.change({ delayMs: 0 })}
              >
                Reset
              </Button>
            </div>
            <p className="ta-secondary ta-sendspin__hint">
              More delay plays later. If this player sounds early, add some.
            </p>
          </div>
          {groups.length > 0 && (
            <SelectField
              label="Move to group"
              value=""
              disabled={busy}
              options={[
                { value: "", label: "Choose a group" },
                ...groups.map((g) => ({
                  value: g.id,
                  label: g.online ? g.name : `${g.name} (offline)`,
                })),
              ]}
              hint="It joins what the group is playing."
              onChange={(e) => {
                if (e.target.value) run({ type: "join", id, groupId: e.target.value });
              }}
            />
          )}
          <RenameForm
            label="Player name"
            name={name}
            disabled={busy}
            onSave={(next) => run({ type: "rename", id, name: next })}
          />
          {forgetting ? (
            <ForgetConfirm
              name={name}
              disabled={busy}
              onKeep={() => setForgetting(false)}
              onForget={() => run({ type: "forget", id })}
            />
          ) : (
            <div className="ta-sendspin__actions">
              {!alone && (
                <Button disabled={busy} onClick={() => run({ type: "separate", id })}>
                  Separate from group
                </Button>
              )}
              <Button variant="ghost" disabled={busy} onClick={() => setForgetting(true)}>
                Forget
              </Button>
            </div>
          )}
        </div>
      )}
    </li>
  );
}

/** One group's players, with the group's own name when it has one. */
export function SendspinGroupPanel({
  group,
  groups,
  change,
  hideTitle = false,
  children,
}: {
  group: SendspinGroup;
  /** Every group, to move players between. */
  groups: SendspinGroup[];
  change: Change;
  /** The page already shows the name. */
  hideTitle?: boolean;
  /** Playback controls: above the members, or below a player on its own. */
  children?: ReactNode;
}) {
  const heading = useId();
  const [renaming, setRenaming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [only] = group.players;
  const alone = group.players.length === 1;
  // A player on its own shares its name with its group, and renaming it renames both.
  const named = !alone || only?.name !== group.name;
  const others = groups.filter((g) => g.id !== group.id);
  const rename = (name: string) => {
    setBusy(true);
    setError(null);
    void change({ type: "renameGroup", groupId: group.id, name })
      .then(
        () => setRenaming(false),
        (e: unknown) => setError(message(e)),
      )
      .finally(() => setBusy(false));
  };
  return (
    <section
      className="ta-sendspin__group"
      {...(named && !hideTitle ? { "aria-labelledby": heading } : { "aria-label": group.name })}
    >
      {named && (
        <div className="ta-sendspin__head">
          {!hideTitle && (
            <h3 id={heading} className="ta-sendspin__title">
              {group.name}
            </h3>
          )}
          <span className="ta-secondary ta-sendspin__count">
            {alone ? "1 player" : `${group.players.length} players`}
          </span>
          <Button
            size="sm"
            variant="ghost"
            aria-expanded={renaming}
            aria-label={`Rename group ${group.name}`}
            onClick={() => setRenaming(!renaming)}
          >
            Rename group
          </Button>
        </div>
      )}
      {named && renaming && (
        <RenameForm label="Group name" name={group.name} disabled={busy} onSave={rename} />
      )}
      {error && (
        <p className="ta-sendspin__problem" role="alert">
          {error}
        </p>
      )}
      {named && children}
      <ul className="ta-sendspin__members" aria-label={`Players in ${group.name}`}>
        {group.players.map((p) => (
          <Member key={p.id} player={p} groups={others} alone={alone} change={change} />
        ))}
      </ul>
      {!named && children}
      {only?.crossfade && (
        <GroupCrossfade
          key={`crossfade-${group.id}`}
          group={group}
          crossfade={only.crossfade}
          change={change}
        />
      )}
    </section>
  );
}

/** One fade setting for the whole group. Saved once the length settles, since saving can restart audio. */
function GroupCrossfade({
  group,
  crossfade,
  change,
}: {
  group: SendspinGroup;
  crossfade: Crossfade;
  change: Change;
}) {
  const fade = useSettledDraft(
    crossfade,
    (next) => change({ type: "crossfade", groupId: group.id, crossfade: next }),
    600,
  );
  return (
    <div role="group" aria-label={`Crossfade in ${group.name}`} className="ta-sendspin__crossfade">
      <CrossfadeSetting
        value={fade.value}
        onChange={fade.change}
        hint="Applies to every player in this group. A change can briefly interrupt what is playing."
      >
        {group.players.some((p) => p.online && p.fallback) && (
          <p className="ta-secondary ta-crossfade__note">
            A browser in this group uses basic playback, so the whole group changes tracks without a
            fade.
          </p>
        )}
      </CrossfadeSetting>
      {fade.error && (
        <p className="ta-sendspin__problem" role="alert">
          {fade.error}
        </p>
      )}
    </div>
  );
}

/** Every saved player by group. Offline ones stay, and can still be changed. */
export function SendspinPlayers({
  directory,
  change,
  groupControls,
}: {
  directory: SendspinDirectory;
  change: Change;
  /** Playback controls for a group that is online. */
  groupControls?: (group: SendspinGroup) => ReactNode;
}) {
  const groups = sendspinGroups(directory.players);
  if (!groups.length)
    return <p className="ta-secondary">No players yet. Pair a browser to add the first one.</p>;
  return (
    <div className="ta-sendspin">
      {groups.map((g) => (
        <SendspinGroupPanel key={g.id} group={g} groups={groups} change={change}>
          {g.online && groupControls?.(g)}
        </SendspinGroupPanel>
      ))}
    </div>
  );
}

// Approval --------------------------------------------------------------------------

function PendingPlayer({
  player,
  change,
}: {
  player: SendspinDirectory["pending"][number];
  change: Change;
}) {
  const [name, setName] = useState(player.name.trim().slice(0, 64));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    void change({ type: "approve", clientId: player.clientId, name: name.trim() })
      .catch((e: unknown) => setError(message(e)))
      .finally(() => setBusy(false));
  };
  return (
    <li className="ta-sendspin__member">
      <div className="ta-sendspin__name">
        <strong>{player.name || "Unnamed player"}</strong>
        <span className="ta-secondary">
          Client ID <span className="ta-data">{player.clientId}</span>
        </span>
      </div>
      <form className="ta-sendspin__rename" onSubmit={submit}>
        <TextField
          label="Save as"
          value={name}
          maxLength={64}
          autoComplete="off"
          onChange={(e) => setName(e.target.value)}
        />
        <Button
          type="submit"
          disabled={busy || !name.trim()}
          aria-label={`Approve ${player.name || "unnamed player"}`}
        >
          Approve
        </Button>
      </form>
      {error && (
        <p className="ta-sendspin__problem" role="alert">
          {error}
        </p>
      )}
    </li>
  );
}

/** Speakers asking to play. Only admins receive any. */
export function SendspinApprovals({
  directory,
  change,
}: {
  directory: SendspinDirectory;
  change: Change;
}) {
  const heading = useId();
  if (!directory.pending.length) return null;
  return (
    <section className="ta-sendspin__group" aria-labelledby={heading}>
      <h3 id={heading} className="ta-sendspin__title">
        Waiting for approval
      </h3>
      <p className="ta-secondary ta-sendspin__hint">
        Check that the client ID matches the one the player shows. Approved players join your
        account.
      </p>
      <ul className="ta-sendspin__members" aria-label="Waiting for approval">
        {directory.pending.map((p) => (
          <PendingPlayer key={p.clientId} player={p} change={change} />
        ))}
      </ul>
    </section>
  );
}

// Pairing ---------------------------------------------------------------------------

/** An address that only works on the device showing it. */
function loopback(url: string) {
  const host = new URL(url).hostname.replace(/^\[|\]$/g, "");
  return (
    host === "localhost" || host.endsWith(".localhost") || host.startsWith("127.") || host === "::1"
  );
}

const clock = (seconds: number) =>
  `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;

/**
 * Asks for a one-use code and shows it with the page to open. The code lives only in this
 * dialog and is dropped when it closes.
 */
export function PairBrowserDialog({
  api,
  open,
  onClose,
  server,
  players,
  variant,
}: {
  api: Pick<SendspinApi, "code">;
  open: boolean;
  onClose: () => void;
  /** The server's address, e.g. "http://nas.local:8350". */
  server: string;
  /** The saved players, to notice when the new browser has paired. */
  players: SendspinPlayer[] | undefined;
  variant?: "dialog" | "sheet";
}) {
  return (
    <Dialog open={open} onClose={onClose} title="Pair browser" {...(variant && { variant })}>
      {open && <PairBrowser api={api} server={server} players={players} />}
    </Dialog>
  );
}

function PairBrowser({
  api,
  server,
  players,
}: {
  api: Pick<SendspinApi, "code">;
  server: string;
  players: SendspinPlayer[] | undefined;
}) {
  const [grant, setGrant] = useState<{ code: string; until: number }>();
  const [now, setNow] = useState(0);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // Who was here before, so a browser that pairs meanwhile stands out.
  const [known, setKnown] = useState<string[] | null>(null);
  if (players && !known) setKnown(players.map((p) => p.id));
  const request = useCallback(() => {
    setBusy(true);
    setError(null);
    void api
      .code()
      .then(
        ({ code, expiresIn }) => {
          const at = Date.now();
          setNow(at);
          setGrant({ code, until: at + expiresIn * 1000 });
        },
        (e: unknown) => setError(message(e)),
      )
      .finally(() => setBusy(false));
  }, [api]);
  useEffect(() => {
    const first = setTimeout(request, 0);
    return () => clearTimeout(first);
  }, [request]);
  useEffect(() => {
    if (!grant) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [grant]);
  const left = grant ? Math.max(0, Math.ceil((grant.until - now) / 1000)) : 0;
  const paired = known && players?.find((p) => p.kind === "browser" && !known.includes(p.id));
  const url = `${server.replace(/\/+$/, "")}/kiosk`;
  const groups = grant && [grant.code.slice(0, 5), grant.code.slice(5)];
  return (
    <div className="ta-sendspin__pair">
      {paired ? (
        <p role="status">
          <strong>{paired.name}</strong> is paired. Choose Start audio in that browser and it
          appears in Tonearm Connect.
        </p>
      ) : (
        <>
          <ol className="ta-sendspin__steps">
            <li>
              On the device that should play, open
              <span className="ta-sendspin__url ta-data">{url}</span>
            </li>
            <li>Enter a name for the player and this code, then choose Pair browser.</li>
            <li>Choose Start audio.</li>
          </ol>
          {loopback(url) && (
            <p className="ta-sendspin__problem">
              This address only works on this device. Use the server’s network address to pair
              another one.
            </p>
          )}
          {groups && left > 0 && (
            <div className="ta-sendspin__code">
              <p
                className="ta-data"
                role="img"
                aria-label={`Code ${[...groups.join("")].join(" ")}`}
              >
                {groups.map((g, i) => (
                  <span key={i}>{g}</span>
                ))}
              </p>
              <p className="ta-secondary">Works once. Expires in {clock(left)}.</p>
            </div>
          )}
          {!grant && busy && <p className="ta-secondary">Getting a code…</p>}
          {grant && left === 0 && <p role="status">This code has expired.</p>}
        </>
      )}
      {error && (
        <p className="ta-sendspin__problem" role="alert">
          {error}
        </p>
      )}
      <div className="ta-sendspin__actions">
        <Button
          variant={left > 0 && !paired ? "glass" : "primary"}
          disabled={busy}
          onClick={() => {
            if (players) setKnown(players.map((p) => p.id));
            request();
          }}
        >
          {paired ? "Pair another browser" : "Get a new code"}
        </Button>
      </div>
      {grant && !paired && left > 0 && (
        <p className="ta-secondary ta-sendspin__hint">A new code replaces this one.</p>
      )}
    </div>
  );
}
