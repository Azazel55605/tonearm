import { useEffect, useRef, useState, type FormEvent } from "react";
import {
  AudioLines,
  Disc3,
  Expand,
  Headphones,
  Link2,
  LogOut,
  Minimize,
  MonitorSpeaker,
  Play,
  ScrollText,
  Volume2,
} from "lucide-react";
import {
  Artwork,
  Button,
  Checkbox,
  IconButton,
  ImmersiveBackdrop,
  LyricsView,
  TextField,
  artStyle,
  useCoverPalette,
  useReducedMotion,
  type Lyrics,
} from "@tonearm/design";
import { Receiver, pair, type Now, type Status, type Session } from "./playback";
import "./kiosk.css";

const modes = [
  ["Listening Room", MonitorSpeaker],
  ["Cover", Disc3],
  ["Lyrics", ScrollText],
  ["Visualizer", AudioLines],
  ["Audio only", Headphones],
] as const;
type Mode = (typeof modes)[number][0];
const key = "tonearm.kiosk";
function saved(): Session | null {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? "null");
    return typeof value?.token === "string" && typeof value.name === "string" ? value : null;
  } catch {
    return null;
  }
}

function useScreen(active: boolean) {
  const [full, setFull] = useState(false);
  useEffect(() => {
    const change = () => setFull(!!document.fullscreenElement);
    document.addEventListener("fullscreenchange", change);
    return () => document.removeEventListener("fullscreenchange", change);
  }, []);
  useEffect(() => {
    if (!active || !navigator.wakeLock) return;
    let closed = false;
    let lock: WakeLockSentinel | undefined;
    const acquire = async () => {
      if (document.hidden || (lock && !lock.released)) return;
      const next = await navigator.wakeLock.request("screen").catch(() => undefined);
      if (closed) void next?.release();
      else lock = next;
    };
    void acquire();
    document.addEventListener("visibilitychange", acquire);
    return () => {
      closed = true;
      document.removeEventListener("visibilitychange", acquire);
      void lock?.release();
    };
  }, [active]);
  return full;
}

export function Kiosk() {
  const [session, setSession] = useState(saved);
  const [name, setName] = useState("");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [player, setPlayer] = useState<Receiver | null>(null);
  const active = player !== null;
  const [basic, setBasic] = useState(typeof AudioContext === "undefined");
  const [status, setStatus] = useState<Status>("Connecting");
  const [now, setNow] = useState<Now | null>(null);
  const [mode, setMode] = useState<Mode>(() => {
    try {
      return (
        modes.find(([v]) => v === localStorage.getItem(key + ".mode"))?.[0] ?? "Listening Room"
      );
    } catch {
      return "Listening Room";
    }
  });

  const full = useScreen(active && mode !== "Audio only");
  const cover = now?.track?.cover ? now.track.url + "/cover" : undefined;
  const { palette } = useCoverPalette(mode === "Audio only" ? undefined : cover);

  useEffect(() => () => player?.close(), [player]);
  function leave() {
    player?.close();
    setNow(null);
    setPlayer(null);
    setError("");
  }
  function forget() {
    leave();
    try {
      localStorage.removeItem(key);
    } catch {
      /* private browsing */
    }
    setSession(null);
    setCode("");
  }
  function start(value: Session) {
    const next = new Receiver(
      value.token,
      setStatus,
      setNow,
      () => {
        forget();
        setError("This player was removed. Use a new code to pair it again.");
      },
      () => {
        leave();
        setError("This player is active in another tab.");
      },
    );
    next.start(basic);
    setPlayer(next);
  }
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (session) {
      start(session);
      return;
    }
    setBusy(true);
    setError("");
    try {
      const result = await pair(code.trim(), name.trim());
      try {
        localStorage.setItem(key, JSON.stringify(result));
      } catch {
        /* session only */
      }
      setSession(result);
      setCode("");
      // A network round trip can use up transient user activation. Leave
      // audio start on its own button so the gesture works on mobile too.
    } catch (e) {
      setError(e instanceof Error ? e.message : "Couldn’t reach Tonearm.");
    } finally {
      setBusy(false);
    }
  }
  const problem = now?.error || error;
  return (
    <main className="kiosk" data-mode={active ? mode : "Setup"} style={artStyle(palette)}>
      {active && mode !== "Audio only" && (
        <ImmersiveBackdrop src={cover} playing={!!now?.playing} />
      )}
      <header className="kiosk-bar">
        <div className="kiosk-brand">
          <img src="/favicon.svg" alt="" />
          Tonearm
        </div>
        {active && (
          <span className="kiosk-status" role="status" data-linked={status === "Connected"}>
            {status} · {now?.name ?? session?.name}
          </span>
        )}
        {document.fullscreenEnabled && (
          <IconButton
            label={full ? "Exit fullscreen" : "Fullscreen"}
            icon={full ? <Minimize /> : <Expand />}
            onClick={() =>
              void (
                full ? document.exitFullscreen() : document.documentElement.requestFullscreen()
              ).catch(() => setError("Fullscreen is unavailable."))
            }
          />
        )}
        {active && <IconButton label="Leave player" icon={<LogOut />} onClick={leave} />}
      </header>
      {!active ? (
        <div className="kiosk-setup">
          <div className="kiosk-deck" aria-hidden="true">
            <div className="kiosk-record">
              <span>
                <AudioLines />
              </span>
            </div>
            <i />
          </div>
          <form className="kiosk-form" onSubmit={submit}>
            <div className="ta-label">Browser player</div>
            <h1>{session ? session.name : "Pair this browser"}</h1>
            {session ? (
              <>
                <p>Start audio here, then select this player in Tonearm Connect.</p>
                <Checkbox
                  label="Use basic playback"
                  hint="Plays compatible files directly. Timing may differ from other speakers."
                  checked={basic}
                  disabled={typeof AudioContext === "undefined"}
                  onChange={(e) => setBasic(e.target.checked)}
                />
              </>
            ) : (
              <>
                <p>
                  Get a pairing code from Tonearm, then give this player a name you’ll recognize in
                  Connect.
                </p>
                <TextField
                  label="Player name"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="Living room"
                  maxLength={64}
                  required
                  autoComplete="off"
                />
                <TextField
                  label="Pairing code"
                  value={code}
                  onChange={(e) => setCode(e.target.value.toUpperCase())}
                  placeholder="XXXXX-XXXXX"
                  required
                  spellCheck={false}
                  autoComplete="one-time-code"
                  maxLength={16}
                  autoCapitalize="characters"
                />
              </>
            )}
            {problem && <p role="alert">{problem}</p>}
            <Button
              type="submit"
              variant="primary"
              icon={session ? <Play /> : <Link2 />}
              disabled={busy || (!session && (!name.trim() || !code.trim()))}
            >
              {session ? "Start audio" : busy ? "Pairing…" : "Pair browser"}
            </Button>
            {session && (
              <Button variant="ghost" onClick={forget}>
                Forget this browser
              </Button>
            )}
          </form>
        </div>
      ) : (
        <>
          {problem && <p role="alert">{problem}</p>}
          {status === "Resume audio" && (
            <Button variant="primary" onClick={() => player.resume()}>
              Resume audio
            </Button>
          )}
          <Stage mode={mode} now={now} cover={cover} analyser={player.analyser} />
          <footer className="kiosk-footer">
            <nav aria-label="Player view">
              {modes.map(([label, Icon]) => (
                <IconButton
                  key={label}
                  label={label}
                  icon={<Icon />}
                  pressed={label === mode}
                  variant={mode === label ? "primary" : "ghost"}
                  onClick={() => {
                    setMode(label);
                    try {
                      localStorage.setItem(key + ".mode", label);
                    } catch {
                      /* session only */
                    }
                  }}
                />
              ))}
            </nav>
            <span className="kiosk-level">
              <Volume2 size={17} />
              {now?.volume ?? "–"}%
            </span>
          </footer>
        </>
      )}
    </main>
  );
}

function Stage({
  mode,
  now,
  cover,
  analyser,
}: {
  mode: Mode;
  now: Now | null;
  cover: string | undefined;
  analyser: AnalyserNode | undefined;
}) {
  const track = now?.track;
  if (!now || !track)
    return (
      <section className="kiosk-idle">
        <MonitorSpeaker size={52} strokeWidth={1.3} />
        <h1>{now ? now.group : "Waiting for Tonearm"}</h1>
        <p>
          {now
            ? "Choose this player in Tonearm Connect to start listening."
            : "This player will reconnect automatically."}
        </p>
      </section>
    );
  if (mode === "Audio only")
    return (
      <section className="kiosk-idle">
        <Headphones />
        <p>Audio only</p>
      </section>
    );
  const art = (
    <Artwork
      src={cover}
      glow
      seed={track.artist + track.album}
      alt={track.album}
      size="100%"
      loading="eager"
    />
  );
  if (mode === "Cover") return <section className="kiosk-art">{art}</section>;
  const position = Math.min(now.positionMs, track.durationMs);
  return (
    <section className="kiosk-stage">
      {mode === "Listening Room" && <div className="kiosk-art">{art}</div>}
      <div className="kiosk-title">
        <div className="ta-label">
          {now.state === "paused"
            ? "Paused"
            : now.playing
              ? "Now playing"
              : now.state === "stopped"
                ? "Stopped"
                : "Buffering"}{" "}
          · {now.group}
        </div>
        <h1>{track.title}</h1>
        <p>{track.artist}</p>
        <span>{track.album}</span>
        <div className="kiosk-time">
          <time>{time(position)}</time>
          <progress value={position} max={track.durationMs || 1} />
          <time>{time(track.durationMs)}</time>
        </div>
      </div>
      {mode === "Lyrics" && <Words key={track.url} url={track.url} position={position} />}
      {mode === "Visualizer" &&
        (analyser ? (
          <Spectrum analyser={analyser} />
        ) : (
          <p>Switch off basic playback to use the visualizer.</p>
        ))}
    </section>
  );
}

function time(ms: number) {
  const seconds = Math.floor(ms / 1000);
  return Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
}

function Words({ url, position }: { url: string; position: number }) {
  const [words, setWords] = useState<Lyrics | null>();
  useEffect(() => {
    const controller = new AbortController();
    void fetch(url + "/lyrics", { signal: controller.signal, credentials: "omit" })
      .then((r) => (r.ok ? r.json() : null))
      .then(setWords)
      .catch(() => setWords(null));
    return () => controller.abort();
  }, [url]);
  return words ? (
    <LyricsView className="kiosk-words" lyrics={words} positionMs={position} />
  ) : (
    <p>{words === undefined ? "Loading lyrics…" : "No lyrics for this track"}</p>
  );
}

function Spectrum({ analyser }: { analyser: AnalyserNode }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const reduced = useReducedMotion();
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!ctx || !canvas) return;
    const bins = new Uint8Array(analyser.frequencyBinCount);
    const draw = () => {
      if (document.hidden) return;
      analyser.getByteFrequencyData(bins);
      const width = canvas.width,
        height = canvas.height;
      ctx.clearRect(0, 0, width, height);
      ctx.fillStyle = getComputedStyle(canvas).color;
      const bin = (i: number) =>
        Math.floor((30 * Math.pow(600, i / 64) * analyser.fftSize) / analyser.context.sampleRate);
      for (let i = 0; i < 64; i++) {
        let peak = 0;
        for (let j = bin(i); j < Math.max(bin(i) + 1, bin(i + 1)); j++)
          peak = Math.max(peak, bins[j] ?? 0);
        const h = Math.max(3, (peak * height) / 255);
        ctx.fillRect((i * width) / 64, height - h, width / 80, h);
      }
    };
    const timer = window.setInterval(draw, reduced ? 250 : 33);
    return () => window.clearInterval(timer);
  }, [analyser, reduced]);
  return <canvas aria-label="Audio spectrum" ref={ref} width={1280} height={640} />;
}
