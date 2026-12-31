/** Where the music plays: this tab, another player, a speaker group or a receiver. */
import { useEffect, useEffectEvent, useState, useSyncExternalStore, type ReactNode } from "react";
import { AppWindow, Cast, Laptop, MonitorSpeaker, RefreshCw, Speaker } from "lucide-react";
import {
  Button,
  Checkbox,
  Dialog,
  IconButton,
  ReceiverStatusBadge,
  Segmented,
  TextField,
  receiverRank,
} from "@tonearm/design";
import { mediaTypes, type Codec, type Quality } from "../index";
import type { Outputs, Remote } from "../client";
import type { BrowserPlayer } from "../index";
import type { ConnectStatus } from "../connect";
import { errorText } from "./data";
import { Loading, Problem } from "./parts";
import type { Playback } from "./playback";
import { isBrowserTab, isSpeakerGroup } from "./text";

const PROTOCOL: Record<Outputs["receivers"][number]["protocol"], string> = {
  chromecast: "Chromecast",
  upnp: "UPnP",
};
const PLAYING = { playing: "Playing", paused: "Paused", stopped: "Not playing" } as const;

const same = (a: Remote | null, b: Remote | null) => a?.kind === b?.kind && a?.id === b?.id;

function Row({
  icon,
  name,
  detail,
  status,
  selected,
  disabled,
  onSelect,
}: {
  icon: ReactNode;
  name: string;
  detail: string;
  status?: ReactNode;
  selected: boolean;
  disabled: boolean;
  onSelect: () => void;
}) {
  return (
    <li>
      <button
        type="button"
        className="player-output"
        aria-pressed={selected}
        disabled={disabled}
        onClick={onSelect}
      >
        <span className="player-folder__icon" aria-hidden="true">
          {icon}
        </span>
        <span className="player-folder__text">
          <span>{name}</span>
          <span className="ta-secondary">{detail}</span>
        </span>
        {selected ? <span className="player-output__selected">Selected</span> : status}
      </button>
    </li>
  );
}

function controlText(tab: ConnectStatus) {
  if (tab.error) return tab.error;
  switch (tab.status) {
    case "off":
      return "Your other devices can't see this tab.";
    case "connecting":
      return "Connecting to Tonearm Connect…";
    case "online":
      return `Your other devices see this tab as ${tab.name}.`;
    case "retrying":
      return "Reconnecting to Tonearm Connect…";
    case "suspended":
      return "Paused while this tab controls another output.";
  }
}

/** This tab as a player for the account's other devices. */
function ThisTab({ player }: { player: BrowserPlayer }) {
  const tab = useSyncExternalStore(player.connect.subscribe, player.connect.getSnapshot);
  const [name, setName] = useState(tab.name);
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="player-tab">
      <Checkbox
        label="Allow control from my devices"
        hint={<span role="status">{controlText(tab)}</span>}
        checked={tab.enabled}
        onChange={(e) => player.connect.setEnabled(e.currentTarget.checked)}
      />
      <form
        className="player-tab__name"
        onSubmit={(e) => {
          e.preventDefault();
          try {
            player.connect.setName(name);
            setName(name.trim());
            setError(null);
          } catch (err) {
            setError(errorText(err));
          }
        }}
      >
        <TextField
          label="Player name"
          value={name}
          maxLength={64}
          autoComplete="off"
          error={error}
          hint="For this tab, until it's closed or reloaded."
          onChange={(e) => setName(e.target.value)}
        />
        <Button type="submit" disabled={!name.trim() || name.trim() === tab.name}>
          Save name
        </Button>
      </form>
    </div>
  );
}

export function OutputPicker({
  player,
  playback,
  pauseHistory,
  onPauseHistory,
  onSelect,
  onPlayHere,
  onClose,
}: {
  player: BrowserPlayer;
  playback: Playback;
  pauseHistory: boolean;
  onPauseHistory: (paused: boolean) => void;
  onSelect: (target: Remote | null, name: string) => Promise<void>;
  /** Replaces the selected output's queue with this browser's. */
  onPlayHere: () => void;
  onClose: () => void;
}) {
  const [outputs, setOutputs] = useState<Outputs | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState(true);
  const [choosing, setChoosing] = useState(false);
  const { target } = playback.remote;
  const read = async () => {
    try {
      setOutputs(await player.api.outputs.list());
      setError(null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setReading(false);
    }
  };
  const first = useEffectEvent(() => void read());
  useEffect(() => {
    const timer = setTimeout(first);
    return () => clearTimeout(timer);
  }, []);
  const choose = (next: Remote | null, name: string) => {
    if (same(next, target)) return;
    setChoosing(true);
    void onSelect(next, name).finally(() => setChoosing(false));
  };
  const receivers = outputs?.receivers.toSorted(
    (a, b) => receiverRank(a.status) - receiverRank(b.status) || a.name.localeCompare(b.name),
  );
  return (
    <Dialog open onClose={onClose} title="Output" variant="sheet" swipeToClose>
      <div className="player-outputs">
        <section aria-label="This browser">
          <ul>
            <Row
              icon={<Laptop size={20} />}
              name="This browser"
              detail={
                playback.local.queue.length
                  ? `${PLAYING[playback.local.state]} · its own queue`
                  : "Plays through this device"
              }
              selected={!target}
              disabled={choosing}
              onSelect={() => choose(null, "This browser")}
            />
          </ul>
        </section>
        <section>
          <div className="player-outputs__head">
            <h3 className="ta-label">Other outputs</h3>
            <IconButton
              label="Refresh outputs"
              size="sm"
              icon={<RefreshCw size={16} />}
              disabled={reading}
              onClick={() => {
                setReading(true);
                void read();
              }}
            />
          </div>
          <p className="ta-secondary">
            Choosing one shows what it's playing and pauses this browser. Its queue stays as it is.
          </p>
          {error && <Problem message={error} />}
          {!outputs && !error && <Loading>Looking for outputs…</Loading>}
          {outputs && !outputs.players.length && !outputs.receivers.length && (
            <p className="ta-secondary">
              Nothing else is available. Open Tonearm on another device, or ask an admin to add a
              receiver.
            </p>
          )}
          <ul aria-label="Other outputs">
            {outputs?.players.map((p) => {
              const next: Remote = { kind: "connect", id: p.id };
              const group = isSpeakerGroup(p.id);
              return (
                <Row
                  key={p.id}
                  icon={
                    group ? (
                      <Speaker size={20} />
                    ) : isBrowserTab(p.id) ? (
                      <AppWindow size={20} />
                    ) : (
                      <MonitorSpeaker size={20} />
                    )
                  }
                  name={p.name}
                  detail={[
                    PLAYING[p.state],
                    group ? "Speaker group" : p.output,
                    !p.mine && "Shared",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                  selected={same(next, target)}
                  disabled={choosing}
                  onSelect={() => choose(next, p.name)}
                />
              );
            })}
            {receivers?.map((r) => {
              const next: Remote = { kind: "receiver", id: r.id };
              return (
                <Row
                  key={r.id}
                  icon={<Cast size={20} />}
                  name={r.name}
                  detail={[PROTOCOL[r.protocol], r.active && "Playing from Tonearm"]
                    .filter(Boolean)
                    .join(" · ")}
                  status={<ReceiverStatusBadge status={r.status} />}
                  selected={same(next, target)}
                  disabled={choosing}
                  onSelect={() => choose(next, r.name)}
                />
              );
            })}
          </ul>
          {target && (
            <div className="player-tab">
              {playback.local.queue.length > 0 && (
                <div className="player-outputs__move">
                  <Button disabled={playback.locked} onClick={onPlayHere}>
                    Play this browser's queue there
                  </Button>
                  <p className="ta-secondary">Replaces what's in its queue now.</p>
                </div>
              )}
              {target.kind === "receiver" || isSpeakerGroup(target.id) ? (
                <Checkbox
                  label="Pause history"
                  hint="Keep new queues you start here out of your listening history. Existing queues keep their setting."
                  checked={pauseHistory}
                  onChange={(e) => onPauseHistory(e.currentTarget.checked)}
                />
              ) : (
                <p className="ta-secondary">
                  {isBrowserTab(target.id)
                    ? "Browser playback stays out of listening history."
                    : "This player uses its own listening history setting."}
                </p>
              )}
            </div>
          )}
        </section>
        <section>
          <h3 className="ta-label">This tab</h3>
          <ThisTab player={player} />
        </section>
      </div>
    </Dialog>
  );
}

const CODECS: [Codec, string][] = [
  ["FLAC", "FLAC"],
  ["ALAC", "ALAC"],
  ["WAV", "WAV"],
  ["AIFF", "AIFF"],
  ["MP3", "MP3"],
  ["AAC", "AAC"],
  ["Opus", "Opus"],
  ["Vorbis", "Vorbis"],
];
const SUPPORT = { probably: "Yes", maybe: "Maybe", "": "No" } as const;
const SENT = {
  original: "This track is sent as the original file.",
  flac: "This track is converted to FLAC on the server.",
  mp3: "This track is converted to 320 kbps MP3 on the server.",
} as const;

/** What this browser asks the server for, and what it says it can play. */
export function BrowserQuality({
  player,
  playback,
}: {
  player: BrowserPlayer;
  playback: Playback;
}) {
  const { codecs, server } = player.local.capabilities;
  const { quality, format } = playback.local;
  const options: { value: Quality; label: string }[] = [
    { value: "auto", label: "Automatic" },
    { value: "original", label: "Original" },
  ];
  if (server.mp3 && codecs.MP3) options.push({ value: "mp3", label: "MP3" });
  return (
    <div className="player-quality">
      <section>
        <h3 className="ta-label">Playback quality</h3>
        <Segmented
          label="Playback quality"
          options={options}
          value={quality}
          onChange={(next) => player.local.setQuality(next)}
        />
        <p className="ta-secondary">
          {quality === "auto"
            ? "Sends the original where this browser can play it, and converts it otherwise."
            : quality === "original"
              ? "Always sends the original. Files this browser can't play won't start."
              : "Always sends 320 kbps stereo MP3 at 48 kHz, to use less data."}{" "}
          {format && SENT[format]}
        </p>
      </section>
      <section>
        <h3 className="ta-label">What this browser says it can play</h3>
        <dl className="player-codecs">
          {CODECS.map(([codec, label]) => (
            <div key={codec} title={mediaTypes[codec]}>
              <dt>{label}</dt>
              <dd className="ta-data ta-secondary">{SUPPORT[codecs[codec]]}</dd>
            </div>
          ))}
        </dl>
        <p className="ta-secondary">
          {server.flac || server.mp3
            ? `The server can convert to ${[server.flac && "FLAC", server.mp3 && "MP3"].filter(Boolean).join(" and ")}.`
            : "The server can't convert audio, so only formats this browser plays will work."}
        </p>
      </section>
    </div>
  );
}
