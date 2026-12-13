import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowLeft, ChevronRight, Disc3, Play, Radio, Search } from "lucide-react";
import { Button, Glass, SelectField, TextField } from "@tonearm/design";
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
} from "../api";

const names = { tunein: "TuneIn Radio", tidal: "TIDAL" };

function message(err: unknown) {
  return err instanceof ApiError ? err.message : "Couldn't reach this provider.";
}

export function Providers() {
  const [list, setList] = useState<ProviderStatus[]>([]);
  const [open, setOpen] = useState<Provider | null>(null);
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
      {list.map((source) => (
        <ProviderPanel
          key={source.provider}
          source={source}
          refresh={refresh}
          expanded={source.provider === open}
          toggle={() => setOpen(open === source.provider ? null : source.provider)}
        />
      ))}
    </div>
  );
}

interface PanelProps {
  source: ProviderStatus;
  refresh: () => Promise<void>;
  expanded: boolean;
  toggle: () => void;
}

function ProviderPanel({ source, refresh, expanded, toggle }: PanelProps) {
  const id = source.provider;
  const radio = id === "tunein";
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
  const account = radio
    ? (source.username ?? "Public stations")
    : source.linked
      ? "Account linked"
      : source.access === "catalog"
        ? "Catalogue only"
        : "Link an account to listen";
  return (
    <Glass as="section" className="admin-panel" aria-labelledby={id + "-title"}>
      <div className="admin-cast-row">
        <div className="admin-provider-title">
          {radio ? <Radio size={22} /> : <Disc3 size={22} />}
          <div>
            <h2 className="ta-title" id={id + "-title"}>
              {names[id]}
            </h2>
            <p className="ta-secondary">
              {source.enabled && source.configured
                ? account
                : source.configured
                  ? "Off"
                  : "Setup required"}
            </p>
          </div>
        </div>
        <div className="admin-row admin-row--start">
          {(source.access === "catalog" || source.access === "playback") && (
            <Button aria-expanded={expanded} onClick={toggle}>
              {expanded ? "Close browser" : "Browse"}
            </Button>
          )}
          {(source.configured || source.enabled) && (
            <Button
              disabled={busy}
              onClick={() =>
                void change(async () => {
                  await api.enableProvider(id, !source.enabled);
                  if (source.enabled) {
                    setLogin(null);
                    if (expanded) toggle();
                  }
                })
              }
              aria-label={(source.enabled ? "Disable " : "Enable ") + names[id]}
            >
              {source.enabled ? "Disable" : "Enable"}
            </Button>
          )}
        </div>
      </div>

      {radio && !source.enabled && (
        <p className="ta-secondary">
          Search live stations, browse by genre or listen to your public presets.
        </p>
      )}
      {!radio && !source.configured && (
        <p className="ta-secondary admin-provider-help">
          Set <code>TONEARM_TIDAL_CLIENT_ID</code> and <code>TONEARM_TIDAL_CLIENT_SECRET</code> in
          the server environment and restart it. Add <code>TONEARM_TIDAL_COUNTRY</code> for
          catalogue search before linking.
        </p>
      )}
      {!radio && !source.linked && (
        <p className="admin-note">
          Device login and full tracks require a TIDAL client with playback access and an active
          subscription.
        </p>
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
      {source.enabled && source.configured && !radio && (
        <div className="admin-row admin-row--start">
          {login ? (
            <>
              <p role="status">
                Enter <strong className="ta-data">{login.userCode}</strong> at{" "}
                <a
                  className="admin-link"
                  href={login.verificationUri}
                  target="_blank"
                  rel="noreferrer"
                >
                  link.tidal.com
                </a>
                . Waiting for approval…
              </p>
              <Button disabled={busy} onClick={disconnect}>
                Cancel
              </Button>
            </>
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
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {expanded && (source.access === "playback" || source.access === "catalog") && (
        <Browser key={[source.access, source.username, source.quality].join("-")} source={source} />
      )}
    </Glass>
  );
}

type Results = ProviderPage & { label: string; query: ProviderQuery };

function Browser({ source }: { source: ProviderStatus }) {
  const [term, setTerm] = useState("");
  const [pages, setPages] = useState<Results[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [playing, setPlaying] = useState<ProviderItem | null>(null);
  const page = pages.at(-1);
  const load = async (label: string, query: ProviderQuery, nested = false) => {
    setBusy(true);
    setError("");
    try {
      const data = await api.providerItems(source.provider, query);
      setPages([...(nested ? pages : []), { label, query, ...data }]);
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
          label={"Search " + names[source.provider]}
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
            const label = kind.charAt(0).toUpperCase() + kind.slice(1);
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
          <ul className="admin-provider-items" role="list">
            {page.items.map((item, index) => (
              <li className="admin-cast-row" key={item.kind + item.id + "-" + index}>
                <div>
                  <span className="ta-label">{item.live ? "Live radio" : item.kind}</span>
                  <p>{item.title}</p>
                  {item.subtitle && <p className="ta-secondary">{item.subtitle}</p>}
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
                    onClick={() => void load(item.title, { kind: item.kind, id: item.id }, true)}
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
                  if (page.next && "kind" in page.query)
                    void load(page.label, { ...page.query, cursor: page.next }, true);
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
