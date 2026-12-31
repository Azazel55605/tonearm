import { Fragment, useEffect, useState } from "react";
import { Check, X } from "lucide-react";
import {
  Button,
  Glass,
  SignalPathPanel,
  formatAudio,
  useMaterials,
  useSystemReducedTransparency,
  type SignalPath,
} from "@tonearm/design";
import type { PlayerState } from "./usePlayer";
import { AndroidAudioDiagnostics } from "./AndroidAudio";
import { LastScene } from "./SceneControls";
import { TimelineCard } from "./Timeline";
import { appInfo, engineSelfTest, inTauri, type AppInfo } from "./bridge";

/** Webview features the design relies on. Missing ones degrade gracefully. */
function featureChecks(): [string, boolean, string][] {
  const css = (p: string, v: string) => typeof CSS !== "undefined" && CSS.supports(p, v);
  return [
    [
      "Backdrop blur",
      css("backdrop-filter", "blur(2px)") || css("-webkit-backdrop-filter", "blur(2px)"),
      "Glass blur. Without it, glass is a flat tint.",
    ],
    ["color-mix()", css("color", "color-mix(in srgb, red, blue)"), "Album-tinted glass."],
    [
      "Registered custom properties",
      typeof CSS !== "undefined" && "registerProperty" in CSS,
      "Smooth colour change between albums.",
    ],
    [
      "View transitions",
      "startViewTransition" in document,
      "Cover morphs into Now Playing. Without it, views switch instantly.",
    ],
    [
      "Container queries",
      css("container-type", "inline-size"),
      "Layouts that adapt to their space.",
    ],
  ];
}

function preference(query: string) {
  return typeof matchMedia === "function" && matchMedia(query).matches;
}

/** Measures frame rate for a few seconds while the UI is on screen. */
function measureFrames(ms: number): Promise<{ fps: number; worstMs: number }> {
  return new Promise((resolve) => {
    let frames = 0;
    let worst = 0;
    let last = performance.now();
    const start = last;
    const tick = (now: number) => {
      worst = Math.max(worst, now - last);
      last = now;
      frames++;
      if (now - start < ms) requestAnimationFrame(tick);
      else resolve({ fps: (frames * 1000) / (now - start), worstMs: worst });
    };
    requestAnimationFrame(tick);
  });
}

type LocalAudio = Pick<
  PlayerState,
  "positionMs" | "bufferedMs" | "outputBuffer" | "signalPath" | "state"
>;
export function Diagnostics({
  playback,
  outputName,
  heading = true,
}: {
  playback?: LocalAudio | undefined;
  outputName?: string;
  /** Off inside Settings, which names the category itself. */
  heading?: boolean;
} = {}) {
  const [info, setInfo] = useState<AppInfo | null | "loading">("loading");
  const [engine, setEngine] = useState<SignalPath | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [frames, setFrames] = useState<{ fps: number; worstMs: number } | "measuring" | null>(null);
  const { glass } = useMaterials();
  const systemReduced = useSystemReducedTransparency();
  const outputStage = playback?.signalPath.stages.find((s) => s.kind === "output");

  useEffect(() => {
    let live = true;
    appInfo()
      .then((i) => live && setInfo(i))
      .catch((e: unknown) => live && setError(String(e)));
    engineSelfTest()
      .then((p) => live && setEngine(p))
      .catch((e: unknown) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, []);

  return (
    <div className="diag">
      {heading && (
        <header className="app-head">
          <h1 className="ta-headline">Diagnostics</h1>
          <p className="ta-secondary">
            What this device and webview support, and a check that the Rust side is reachable.
          </p>
        </header>
      )}

      {inTauri() && <TimelineCard />}
      {inTauri() && <LastScene />}

      <div className="app-stacks">
        <div className="app-stack">
          {info && info !== "loading" && info.os === "android" && <AndroidAudioDiagnostics />}

          {info && info !== "loading" && !info.mobile && playback && (
            <Glass level="regular" className="diag-card">
              <h2 className="ta-title">Audio output</h2>
              <dl className="diag-list">
                <dt>Output</dt>
                <dd>{outputName}</dd>
                {outputStage?.input && (
                  <>
                    <dt>PCM sent to the output</dt>
                    <dd>{formatAudio(outputStage.input)}</dd>
                  </>
                )}
                <dt>Playback</dt>
                <dd>{playback.state}</dd>
                <dt>Server audio buffered ahead</dt>
                <dd>
                  {playback.bufferedMs === null
                    ? "—"
                    : `${(Math.max(0, playback.bufferedMs - playback.positionMs) / 1000).toFixed(1)} s`}
                </dd>
                <dt>PCM queued at the output</dt>
                <dd>
                  {playback.outputBuffer?.queued == null
                    ? "—"
                    : `${playback.outputBuffer.queued} ms`}
                </dd>
                <dt>Output buffer capacity</dt>
                <dd>
                  {playback.outputBuffer?.capacity == null
                    ? "—"
                    : `${playback.outputBuffer.capacity} ms`}
                </dd>
                <dt>Output underruns</dt>
                <dd>{playback.outputBuffer?.underruns ?? "—"}</dd>
                {outputStage?.properties
                  .filter(
                    (p) =>
                      ["sampleRate", "graphRate", "mixerRate", "sampleFormat"].includes(p.key) &&
                      p.reported,
                  )
                  .map((p) => (
                    <Fragment key={p.key}>
                      <dt>
                        {
                          {
                            sampleRate: "Stream rate",
                            graphRate: "PipeWire graph rate",
                            mixerRate: "Windows mixer rate",
                            sampleFormat: "PCM format",
                          }[p.key]
                        }
                      </dt>
                      <dd>
                        {p.reported}
                        {p.key === "sampleFormat" ? "" : " Hz"}
                      </dd>
                    </Fragment>
                  ))}
              </dl>
            </Glass>
          )}

          <Glass level="regular" className="diag-card">
            <h2 className="ta-title">App</h2>
            {info === "loading" && <p className="ta-secondary">Checking…</p>}
            {info === null && (
              <p className="ta-secondary">
                Running in a browser preview, so there is no Rust backend. Start the app with{" "}
                <span className="ta-data">pnpm tauri dev</span> to test the bridge.
              </p>
            )}
            {info && info !== "loading" && (
              <dl className="diag-list">
                <dt>Version</dt>
                <dd className="ta-data">{info.version}</dd>
                <dt>Platform</dt>
                <dd className="ta-data">
                  {info.os} · {info.arch} · {info.mobile ? "mobile" : "desktop"}
                </dd>
                <dt>Build</dt>
                <dd className="ta-data">{info.debug ? "debug" : "release"}</dd>
              </dl>
            )}
            {error && <p className="ta-secondary">The Rust side returned an error: {error}</p>}
            <dl className="diag-list">
              <dt>Webview</dt>
              <dd className="ta-data diag-ua">{navigator.userAgent}</dd>
              <dt>Viewport</dt>
              <dd className="ta-data">
                {window.innerWidth} × {window.innerHeight} ·{" "}
                {Math.round(window.devicePixelRatio * 100) / 100}x
              </dd>
            </dl>
          </Glass>
        </div>
        <div className="app-stack">
          <Glass level="regular" className="diag-card">
            <h2 className="ta-title">Webview features</h2>
            <ul className="diag-features" role="list">
              {featureChecks().map(([name, ok, what]) => (
                <li key={name}>
                  <span className="diag-mark" data-ok={ok || undefined}>
                    {ok ? (
                      <Check size={16} aria-hidden="true" />
                    ) : (
                      <X size={16} aria-hidden="true" />
                    )}
                    {ok ? "Supported" : "Not supported"}
                  </span>
                  <span>
                    <strong>{name}</strong>
                    <span className="ta-secondary"> — {what}</span>
                  </span>
                </li>
              ))}
            </ul>
            <dl className="diag-list">
              <dt>Reduce motion</dt>
              <dd>{preference("(prefers-reduced-motion: reduce)") ? "On (system)" : "Off"}</dd>
              <dt>Reduce transparency</dt>
              <dd>{systemReduced ? "On (system)" : !glass ? "On (this app)" : "Off"}</dd>
            </dl>
            <div className="diag-actions">
              <Button
                onClick={() => {
                  setFrames("measuring");
                  void measureFrames(5000).then(setFrames);
                }}
                disabled={frames === "measuring"}
              >
                {frames === "measuring" ? "Measuring for 5 s…" : "Measure frame rate"}
              </Button>
            </div>
            {frames && frames !== "measuring" && (
              <p className="ta-data">
                {frames.fps.toFixed(1)} fps average · slowest frame {frames.worstMs.toFixed(1)} ms
              </p>
            )}
            <p className="ta-tertiary diag-hint">
              Tip: measure while scrolling the album grid or with Now Playing open to see how blur
              performs on this device.
            </p>
          </Glass>

          <Glass level="regular" className="diag-card">
            <h2 className="ta-title">Engine bridge</h2>
            {engine ? (
              <SignalPathPanel path={engine} />
            ) : (
              <p className="ta-secondary">
                {inTauri()
                  ? "Waiting for the engine self-test…"
                  : "Available in the app only: a test signal is sent through the Rust engine and its Signal Path is shown here."}
              </p>
            )}
          </Glass>
        </div>
      </div>
    </div>
  );
}
