import { useCallback, useEffect, useRef, useState } from "react";
import {
  Archive,
  ArrowLeft,
  ChevronRight,
  CirclePlay,
  Disc3,
  Play,
  Podcast,
  Radio,
  RadioReceiver,
  RadioTower,
  Sun,
  Search,
  Settings2,
  Waves,
} from "lucide-react";
import { Button, Dialog, Glass, SelectField, TextField } from "@tonearm/design";
import { DiscogsCard } from "./Discogs";
import {
  api,
  ApiError,
  type DeviceLogin,
  type Provider,
  type ProviderStatus,
  type ProviderItem,
  type ProviderPage,
  type ProviderQuery,
  type TidalQuality,
  type YouTubeQuality,
} from "../api";

export const providerNames: Record<Provider, string> = {
  tunein: "TuneIn Radio",
  tidal: "TIDAL",
  ytmusic: "YouTube Music",
  sunshine: "SUNSHINE LIVE",
  orf: "ORF Sound",
  ard: "ARD Sounds",
  archive: "Internet Archive",
  ambient: "Ambient sound",
  podcasts: "Podcasts",
};

/** Sources that need no account, with what turning them on offers. */
const openSources: Partial<Record<Provider, string>> = {
  sunshine: "68 electronic music channels, live. No account needed.",
  orf: "Live radio, catch-up and podcasts from Ö1, Ö3, FM4 and the nine regional stations. No account needed.",
  ard: "30 live stations, plus shows and episodes on demand. No account needed.",
  archive: "Public recordings and live concerts, in FLAC or MP3. No account needed.",
  podcasts: "Each listener can subscribe to public or private podcast feeds.",
  ambient: "Noise, ocean, rain and wind, made on this server for shared receivers.",
};

const collectionNames: Record<string, string> = {
  regions: "Regional",
  replay: "Catch-up",
};
const collectionLabel = (kind: string) =>
  collectionNames[kind] ?? kind.charAt(0).toUpperCase() + kind.slice(1);

const ARD_NOTICE_URL =
  "https://hilfe.ard.de/ard-sounds/radio-und-livestreams-as/radio-livestreams-auf-drittplattformen/";

function SourceIcon({ id }: { id: Provider }) {
  if (id === "tidal") return <Disc3 size={22} />;
  if (id === "ytmusic") return <CirclePlay size={22} />;
  if (id === "archive") return <Archive size={22} />;
  if (id === "ambient") return <Waves size={22} />;
  if (id === "podcasts") return <Podcast size={22} />;
  if (id === "sunshine") return <Sun size={22} />;
  if (id === "orf") return <RadioTower size={22} />;
  if (id === "ard") return <RadioReceiver size={22} />;
  return <Radio size={22} />;
}

/** The first thing that plays: an item in the first collection, or inside its first container. */
async function firstPlayable(source: ProviderStatus): Promise<ProviderItem> {
  const kind = source.collections[0];
  if (!kind) throw new Error("This source has nothing to browse.");
  const page = await api.providerItems(source.provider, { kind });
  const direct = page.items.find((i) => i.stream);
  if (direct) return direct;
  for (const container of page.items.filter((i) => !i.stream).slice(0, 3)) {
    const inner = await api.providerItems(source.provider, {
      kind: container.kind,
      id: container.id,
    });
    const found = inner.items.find((i) => i.stream);
    if (found) return found;
  }
  throw new Error("Nothing here can be played right now.");
}

function message(err: unknown) {
  if (err instanceof ApiError) return err.message;
  // Our own errors, e.g. from Test playback; fetch failures are TypeErrors.
  if (err instanceof Error && err.constructor === Error) return err.message;
  return "Couldn't reach this provider.";
}

export function Providers({ userId }: { userId?: number }) {
  const [list, setList] = useState<ProviderStatus[]>([]);
  const [error, setError] = useState("");
  const refresh = useCallback(async () => {
    setList(await api.providers());
    setError("");
  }, []);
  useEffect(() => {
    let active = true;
    void api.providers().then(
      (data) => {
        if (active) setList(data);
      },
      (err: unknown) => {
        if (active) setError(message(err));
      },
    );
    return () => {
      active = false;
    };
  }, []);
  return (
    <div className="admin-stack">
      <p className="ta-secondary">
        Enable sources for everyone on this server. Each person links their own account.
      </p>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      <div className="admin-provider-grid">
        {list.map((source) => (
          <ProviderPanel key={source.provider} userId={userId} source={source} refresh={refresh} />
        ))}
        <DiscogsCard />
      </div>
    </div>
  );
}

interface PanelProps {
  userId: number | undefined;
  source: ProviderStatus;
  refresh: () => Promise<void>;
}

/** One source as a card. Its account and its music open in dialogs. */
function ProviderPanel({ source, refresh, userId }: PanelProps) {
  const id = source.provider;
  const radio = id === "tunein";
  const tidal = id === "tidal";
  /** No account, link or quality forms. */
  const about = openSources[id];
  const [view, setView] = useState<"settings" | "browse" | null>(null);
  const [testing, setTesting] = useState<ProviderItem | null>(null);
  const [username, setUsername] = useState(source.username ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [login, setLogin] = useState<DeviceLogin | null>(null);
  const change = async (action: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await action();
      await refresh();
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  };
  useEffect(() => {
    if (!tidal || !source.enabled || !source.configured || source.linked || busy || login) return;
    let active = true;
    void api
      .tidalLogin()
      .then((status) => {
        if (!active) return;
        if (status.pending) setLogin(status.pending);
        else if (status.linked) void refresh();
      })
      .catch(() => {
        // Older servers only understand starting a login.
      });
    return () => {
      active = false;
    };
  }, [tidal, source.enabled, source.configured, source.linked, busy, login, refresh]);
  useEffect(() => {
    if (!login || !source.enabled) return;
    let active = true;
    const poll = async () => {
      try {
        const progress = await api.pollTidal();
        if (!active) return;
        if (progress.linked) {
          await refresh();
          if (active) setLogin(null);
        } else {
          timer = window.setTimeout(() => void poll(), Math.max(1, progress.retryAfter) * 1000);
        }
      } catch (err) {
        if (active) {
          setLogin(null);
          setError(message(err));
        }
      }
    };
    let timer = window.setTimeout(() => void poll(), login.interval * 1000);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [login, source.enabled, refresh]);

  const disconnect = () =>
    void change(async () => {
      await api.disconnectProvider(id);
      setUsername("");
      setLogin(null);
    });
  const account = about
    ? id === "ambient"
      ? "Generated audio"
      : id === "podcasts"
        ? "Personal subscriptions"
        : "Public access"
    : radio
      ? (source.username ?? "Public stations")
      : source.linked
        ? (source.username ?? "Account linked")
        : source.access === "catalog"
          ? "Catalogue only"
          : "Link an account to listen";
  const running = source.enabled && source.configured;
  const canBrowse = source.access === "catalog" || source.access === "playback";
  const hasSettings =
    source.linked ||
    (tidal && !source.configured) ||
    (running && (tidal || radio || id === "ytmusic"));
  const summary =
    about ??
    (radio
      ? "Search live stations, browse by genre or listen to your public presets."
      : id === "ytmusic"
        ? source.configured
          ? "Experimental. Search, browse your library and play music with YouTube Premium or YouTube Music Premium."
          : "Use the full or NVIDIA server image to enable YouTube Music."
        : "Search, your collection and playlists. Full tracks need an active subscription.");
  const problem = error && (
    <p className="admin-error" role="alert">
      {error}
    </p>
  );
  return (
    <Glass as="section" className="admin-panel admin-provider" aria-labelledby={id + "-title"}>
      <div className="admin-provider__text">
        <div className="admin-provider-title">
          <SourceIcon id={id} />
          <div>
            <h2 className="ta-title" id={id + "-title"}>
              {providerNames[id]}
            </h2>
            <p className="ta-secondary">
              {running
                ? login
                  ? "Waiting for approval"
                  : account
                : source.configured
                  ? "Off"
                  : "Setup required"}
            </p>
          </div>
        </div>
        <p className="ta-secondary">{summary}</p>
        {testing && source.enabled && (
          <Listen key={testing.stream} item={testing} stop={() => setTesting(null)} />
        )}
        {testing && id === "ard" && <ArdNotice />}
        {!view && problem}
      </div>
      <div className="admin-tile__actions">
        {canBrowse && (
          <Button
            size="sm"
            aria-label={"Browse " + providerNames[id]}
            onClick={() => setView("browse")}
          >
            Browse
          </Button>
        )}
        {hasSettings && (
          <Button
            size="sm"
            icon={<Settings2 size={16} />}
            aria-label={(source.linked || radio ? "Settings for " : "Set up ") + providerNames[id]}
            onClick={() => setView("settings")}
          >
            {source.linked || radio ? "Settings" : "Set up"}
          </Button>
        )}
        {about && source.access === "playback" && (
          <Button
            size="sm"
            disabled={busy}
            onClick={() =>
              void change(async () => {
                setTesting(null);
                setTesting(await firstPlayable(source));
              })
            }
          >
            Test playback
          </Button>
        )}
        {(source.configured || source.enabled) && (
          <Button
            size="sm"
            variant="ghost"
            disabled={busy}
            onClick={() =>
              void change(async () => {
                await api.enableProvider(id, !source.enabled);
                if (source.enabled) {
                  setLogin(null);
                  setTesting(null);
                }
              })
            }
            aria-label={(source.enabled ? "Disable " : "Enable ") + providerNames[id]}
          >
            {source.enabled ? "Disable" : "Enable"}
          </Button>
        )}
      </div>
      <Dialog
        open={view !== null}
        onClose={() => {
          setView(null);
          setError("");
        }}
        title={view === "browse" ? "Browse " + providerNames[id] : providerNames[id]}
        className="ta-dialog--wide admin-dialog"
      >
        {view === "settings" && (
          <div className="admin-stack">
            {tidal && !source.configured && (
              <p className="ta-secondary admin-provider-help">
                Set <code>TONEARM_TIDAL_CLIENT_ID</code> and{" "}
                <code>TONEARM_TIDAL_CLIENT_SECRET</code> in the server environment and restart it.
                Add <code>TONEARM_TIDAL_COUNTRY</code> for catalogue search before linking.
              </p>
            )}
            {tidal && !source.linked && (
              <p className="admin-note">
                Device login and full tracks require a TIDAL client with playback access and an
                active subscription.
              </p>
            )}
            {id === "ytmusic" && running && (
              <YouTubeSettings
                key={[source.linked, source.quality, source.username].join("-")}
                userId={userId}
                source={source}
                busy={busy}
                change={change}
                disconnect={disconnect}
              />
            )}
            {source.enabled && source.configured && radio && (
              <form
                className="admin-inline-form"
                onSubmit={(e) => {
                  e.preventDefault();
                  void change(() => api.providerAccount(id, { username: username.trim() }));
                }}
              >
                <TextField
                  label="Public TuneIn username"
                  hint="Optional. Used to look up your saved stations."
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                />
                <Button
                  type="submit"
                  disabled={busy || !username.trim() || username.trim() === source.username}
                >
                  Save profile
                </Button>
                {source.linked && (
                  <Button variant="ghost" disabled={busy} onClick={disconnect}>
                    Remove profile
                  </Button>
                )}
              </form>
            )}
            {source.enabled && source.configured && tidal && (
              <div className="admin-row admin-row--start">
                {login ? (
                  <TidalLogin
                    login={login}
                    busy={busy}
                    onRestart={() => void change(async () => setLogin(await api.startTidal()))}
                    onCancel={() =>
                      void change(async () => {
                        // Legacy servers rely on this page to poll. Stop polling
                        // and let the code expire without unlinking the account.
                        if (login.loginId) await api.cancelTidal(login.loginId);
                        setLogin(null);
                      })
                    }
                  />
                ) : source.linked ? (
                  <>
                    <SelectField
                      label="Preferred quality"
                      value={source.quality ?? "lossless"}
                      disabled={busy}
                      options={[
                        { value: "high", label: "High" },
                        { value: "lossless", label: "Lossless" },
                        { value: "max", label: "Max" },
                      ]}
                      onChange={(e) =>
                        void change(() =>
                          api.providerAccount(id, { quality: e.target.value as TidalQuality }),
                        )
                      }
                    />
                    <Button variant="ghost" disabled={busy} onClick={disconnect}>
                      Unlink account
                    </Button>
                  </>
                ) : (
                  <Button
                    disabled={busy}
                    onClick={() => void change(async () => setLogin(await api.startTidal()))}
                  >
                    Link TIDAL
                  </Button>
                )}
              </div>
            )}
            {(!source.enabled || !source.configured) && source.linked && (
              <div>
                <Button disabled={busy} onClick={disconnect}>
                  {radio ? "Remove profile" : "Unlink account"}
                </Button>
              </div>
            )}

            {problem}
          </div>
        )}
        {view === "browse" && (
          <div className="admin-stack">
            {id === "ard" && <ArdNotice />}
            {canBrowse ? (
              <Browser
                key={[source.access, source.username, source.quality].join("-")}
                source={source}
              />
            ) : (
              <p className="ta-secondary">This source is off or needs an account.</p>
            )}
            {problem}
          </div>
        )}
      </Dialog>
    </Glass>
  );
}

function YouTubeSettings({
  userId,
  source,
  busy,
  change,
  disconnect,
}: Pick<PanelProps, "userId" | "source"> & {
  busy: boolean;
  change: (action: () => Promise<void>) => Promise<void>;
  disconnect: () => void;
}) {
  const [replace, setReplace] = useState(false);
  const [testing, setTesting] = useState(false);
  const [result, setResult] = useState("");
  const probe = useRef<AbortController | null>(null);
  useEffect(() => () => probe.current?.abort(), []);

  const test = async () => {
    const controller = new AbortController();
    probe.current = controller;
    setTesting(true);
    setResult("");
    try {
      const { kbps, rate } = await api.testYouTube(controller.signal);
      const audio = ["AAC", kbps && `${kbps} kbps`, rate && `${rate / 1000} kHz`]
        .filter(Boolean)
        .join(" · ");
      const fallback = source.quality === "high" && kbps > 0 && kbps < 200;
      setResult(
        `Received ${audio}.${fallback ? " High was requested. YouTube returned a lower bitrate." : ""}`,
      );
    } catch (err) {
      if (!controller.signal.aborted) setResult(message(err));
    } finally {
      setTesting(false);
    }
  };
  const link = (input: { cookie: string } | { importAndRemove: true }) =>
    void change(async () => {
      await api.linkYouTube(input);
      setReplace(false);
      setResult("");
    });

  if (!source.linked || replace) {
    const secure =
      window.isSecureContext ?? ["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);
    return (
      <div className="admin-stack admin-provider-help">
        <p className="ta-secondary">
          Experimental. Use your own YouTube Music Premium session. Your cookie grants account
          access. Tonearm encrypts it on this server. Link again when the session expires.
        </p>
        {secure ? (
          <form
            className="admin-inline-form"
            autoComplete="off"
            onSubmit={(event) => {
              event.preventDefault();
              const form = event.currentTarget;
              const cookie = String(new FormData(form).get("cookie") ?? "").trim();
              form.reset();
              if (!busy && cookie) link({ cookie });
            }}
          >
            <TextField
              name="cookie"
              type="password"
              label="YouTube Music session cookie"
              hint="Use only the Cookie value for music.youtube.com. Keep it private."
              required
              maxLength={16400}
              autoComplete="off"
              disabled={busy}
            />
            <Button type="submit" disabled={busy}>
              {busy ? "Checking…" : "Link YouTube Music"}
            </Button>
          </form>
        ) : (
          <>
            <p className="ta-secondary">
              Open Tonearm over HTTPS or localhost to enter a session cookie.
              {userId && (
                <>
                  {" "}
                  You can also save its value in <code>ytmusic-{userId}.txt</code> in the server
                  config folder. Tonearm removes this file after a successful import.
                </>
              )}
            </p>
            {userId && (
              <div>
                <Button disabled={busy} onClick={() => link({ importAndRemove: true })}>
                  {busy ? "Checking…" : "Link and remove file"}
                </Button>
              </div>
            )}
          </>
        )}
        {replace && (
          <div>
            <Button variant="ghost" disabled={busy} onClick={() => setReplace(false)}>
              Cancel
            </Button>
          </div>
        )}
      </div>
    );
  }
  return (
    <div className="admin-stack admin-provider-help">
      <div className="admin-row admin-row--start">
        <SelectField
          label="YouTube Music quality"
          value={source.quality ?? "high"}
          options={[
            { value: "normal", label: "Normal · 128 kbps" },
            { value: "high", label: "High · 256 kbps" },
          ]}
          disabled={busy || testing}
          onChange={(e) =>
            void change(() =>
              api.providerAccount("ytmusic", { quality: e.target.value as YouTubeQuality }),
            )
          }
        />
        <Button disabled={busy || testing} onClick={() => void test()}>
          {testing ? "Testing…" : "Test playback"}
        </Button>
        <Button variant="ghost" disabled={busy || testing} onClick={() => setReplace(true)}>
          Link again
        </Button>
        <Button variant="ghost" disabled={busy} onClick={disconnect}>
          Unlink account
        </Button>
      </div>
      <p role="status" className="ta-secondary">
        {testing
          ? "Opening a test track…"
          : result || "Test playback checks the audio and bitrate of a sample track."}
      </p>
    </div>
  );
}

function useSecondsLeft(expiresAt: number | undefined) {
  const known = typeof expiresAt === "number" && Number.isFinite(expiresAt);
  const left = () => (known ? Math.max(0, Math.round(expiresAt - Date.now() / 1000)) : null);
  const [seconds, setSeconds] = useState(left);
  useEffect(() => {
    if (!known) return;
    const tick = () => setSeconds(Math.max(0, Math.round(expiresAt - Date.now() / 1000)));
    tick();
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [known, expiresAt]);
  return known ? seconds : null;
}

function clock(seconds: number) {
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

/** The device code, where to approve it and how long it lasts. */
function TidalLogin({
  login,
  busy,
  onRestart,
  onCancel,
}: {
  login: DeviceLogin;
  busy: boolean;
  onRestart: () => void;
  onCancel: () => void;
}) {
  // Older servers leave out the expiry; then there's no countdown.
  const left = useSecondsLeft(login.expiresAt as number | undefined);
  const expired = left === 0;
  const direct = !!login.verificationUriComplete;
  return (
    <div className="admin-tidal-login" data-expired={expired || undefined}>
      <div className="admin-tidal-login__code">
        <span className="ta-label">Code</span>
        <strong className="ta-data">{login.userCode}</strong>
        {left !== null && (
          <span className="ta-secondary">{expired ? "Expired" : `Expires in ${clock(left)}`}</span>
        )}
      </div>
      <div className="admin-tidal-login__steps">
        {expired ? (
          <p role="status">This code expired. Get a new one to try again.</p>
        ) : (
          <>
            <p className="ta-secondary">
              {direct
                ? "Approve this server in TIDAL. The code is filled in for you."
                : "Open TIDAL and enter the code to approve this server."}{" "}
              The server finishes linking on its own, even if you close this page.
            </p>
            <p role="status" className="admin-tidal-login__wait">
              Waiting for approval…
            </p>
          </>
        )}
        <div className="admin-row admin-row--start">
          {expired ? (
            <Button variant="primary" disabled={busy} onClick={onRestart}>
              Get a new code
            </Button>
          ) : (
            <a
              className="ta-button"
              data-variant="primary"
              data-size="md"
              href={login.verificationUriComplete ?? login.verificationUri}
              target="_blank"
              rel="noreferrer"
            >
              {direct ? "Open TIDAL to approve" : "Open link.tidal.com"}
            </a>
          )}
          <Button variant="ghost" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
        </div>
      </div>
    </div>
  );
}

type Results = ProviderPage & {
  label: string;
  query: ProviderQuery;
  /** Internet Archive: where the album comes from. */
  source: ProviderItem["source"];
  /** Internet Archive: the encodings on offer, FLAC first. */
  formats: string[];
};

function Browser({ source }: { source: ProviderStatus }) {
  const [term, setTerm] = useState("");
  const [pages, setPages] = useState<Results[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [playing, setPlaying] = useState<ProviderItem | null>(null);
  const page = pages.at(-1);
  /** `replace`: the same page again, e.g. in another format. `from`: the item opened. */
  const load = async (
    label: string,
    query: ProviderQuery,
    nested = false,
    replace = false,
    from?: ProviderItem,
  ) => {
    setBusy(true);
    setError("");
    try {
      const data = await api.providerItems(source.provider, query);
      const formats = [...new Set(data.items.flatMap((i) => i.formats ?? []))].sort((a, b) =>
        a === "flac" ? -1 : b === "flac" ? 1 : a.localeCompare(b),
      );
      const archive = source.provider === "archive";
      const previous = replace ? pages.at(-1) : undefined;
      const next: Results = {
        label,
        query,
        ...data,
        source: from?.source ?? previous?.source ?? data.items.find((i) => i.source)?.source,
        formats: archive && "kind" in query && query.kind === "album" ? formats : [],
      };
      setPages([...(nested ? (replace ? pages.slice(0, -1) : pages) : []), next]);
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="admin-stack admin-provider-browser">
      <form
        className="admin-inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!busy && term.trim()) void load(term, { q: term.trim() });
        }}
      >
        <TextField
          label={"Search " + providerNames[source.provider]}
          value={term}
          onChange={(e) => setTerm(e.target.value)}
        />
        <Button icon={<Search size={16} />} type="submit" disabled={busy || !term.trim()}>
          Search
        </Button>
      </form>
      {source.collections.length > 0 && (
        <div className="admin-row admin-row--start">
          {source.collections.map((kind) => {
            const label = collectionLabel(kind);
            return (
              <Button
                size="sm"
                key={kind}
                disabled={busy}
                onClick={() => void load(label, { kind })}
              >
                {label}
              </Button>
            );
          })}
        </div>
      )}
      {playing && <Listen key={playing.stream} item={playing} stop={() => setPlaying(null)} />}
      {busy && <p role="status">Loading…</p>}
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {page && (
        <>
          <div className="admin-row admin-row--start">
            {pages.length > 1 && (
              <Button
                size="sm"
                disabled={busy}
                icon={<ArrowLeft size={16} />}
                onClick={() => {
                  setPages(pages.slice(0, -1));
                  setError("");
                }}
              >
                Back
              </Button>
            )}
            <h3 className="ta-title">{page.label}</h3>
          </div>
          {page.items.length === 0 && <p className="ta-secondary">No results.</p>}
          {page.source && <Attribution source={page.source} />}
          {page.formats.length > 1 && "kind" in page.query && (
            <SelectField
              label="Preferred format"
              hint="FLAC is lossless. MP3 is smaller."
              value={page.query.format ?? page.formats[0] ?? ""}
              disabled={busy}
              options={page.formats.map((f) => ({ value: f, label: f.toUpperCase() }))}
              onChange={(e) => {
                if ("kind" in page.query)
                  void load(page.label, { ...page.query, format: e.target.value }, true, true);
              }}
            />
          )}
          <ul className="admin-provider-items" role="list">
            {page.items.map((item, index) => (
              <li className="admin-cast-row" key={item.kind + item.id + "-" + index}>
                <div>
                  <span className="ta-label">{item.live ? "Live radio" : itemLabel(item)}</span>
                  <p>{item.title}</p>
                  {item.subtitle && <p className="ta-secondary">{item.subtitle}</p>}
                  {item.kind === "album" && item.source?.rights && (
                    <p className="ta-secondary">{item.source.rights}</p>
                  )}
                </div>
                {item.stream ? (
                  <Button
                    icon={<Play size={16} />}
                    aria-label={"Play " + item.title}
                    onClick={() => setPlaying(item)}
                  >
                    Play
                  </Button>
                ) : item.kind === "track" || item.kind === "station" ? (
                  <span className="admin-note">
                    {source.linked ? "Unavailable" : "Catalogue only"}
                  </span>
                ) : (
                  <Button
                    icon={<ChevronRight size={16} />}
                    aria-label={"Open " + item.title}
                    disabled={busy}
                    onClick={() =>
                      void load(item.title, { kind: item.kind, id: item.id }, true, false, item)
                    }
                  >
                    Open
                  </Button>
                )}
              </li>
            ))}
          </ul>
          {page.next && (
            <div>
              <Button
                disabled={busy}
                onClick={() => {
                  if (page.next) void load(page.label, { ...page.query, cursor: page.next }, true);
                }}
              >
                Next page
              </Button>
            </div>
          )}
        </>
      )}
    </div>
  );
}

function Listen({ item, stop }: { item: ProviderItem; stop: () => void }) {
  const audio = useRef<HTMLAudioElement>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const element = audio.current;
    if (!element || !item.stream) return;
    element.src =
      item.live && !element.canPlayType("audio/aac") ? item.stream + "?prefer=mp3" : item.stream;
    return () => {
      element.pause();
      element.removeAttribute("src");
      element.load();
    };
  }, [item.stream, item.live]);
  return (
    <div className="admin-cast-row">
      <strong>{item.title}</strong>
      <audio
        ref={audio}
        aria-label={item.title}
        controls
        autoPlay
        onError={() => setFailed(true)}
      />
      <Button size="sm" onClick={stop}>
        Stop
      </Button>
      {failed && (
        <p role="alert" className="admin-error">
          Couldn't play this stream in the browser. Check the source and audio format.
        </p>
      )}
    </div>
  );
}

function Attribution({ source }: { source: NonNullable<ProviderItem["source"]> }) {
  return (
    <div className="admin-stack">
      {source.rights && <p className="ta-secondary">{source.rights}</p>}
      <div className="admin-row admin-row--start">
        <a href={source.url} target="_blank" rel="noreferrer">
          View on Internet Archive
        </a>
        {source.license && (
          <a href={source.license} target="_blank" rel="noreferrer">
            License
          </a>
        )}
      </div>
    </div>
  );
}

function itemLabel(item: ProviderItem) {
  if (item.provider === "podcasts") return item.kind === "album" ? "Podcast" : "Episode";
  if (item.provider === "ard" || item.provider === "orf") {
    if (item.kind === "album") return "Programme";
    if (item.kind === "track") return item.provider === "ard" ? "Episode" : "Recording";
  }
  return item.kind;
}

function ArdNotice() {
  return (
    <p className="ta-secondary">
      Some stations only play in their own region, and the broadcaster sees this server’s location.
      A station that doesn’t start may also be off the air.{" "}
      <a href={ARD_NOTICE_URL} target="_blank" rel="noreferrer">
        About regional availability
      </a>
    </p>
  );
}
