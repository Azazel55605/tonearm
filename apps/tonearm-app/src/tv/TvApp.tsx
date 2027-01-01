import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ErrorBoundary } from "@tonearm/design";
import { Home, Library, ListMusic, Radio, Search, Settings, Sparkles, Waves } from "lucide-react";
import { errorText, server, type ServerInfo } from "../bridge";
import { DeviceStore, DeviceStoreProvider } from "../device";
import { useSceneNotices } from "../sceneStore";
import { tunerStore, useTuner } from "../tunerStore";
import { useTvBack } from "./back";
import { TvProvider, type TvContextValue } from "./context";
import { sectionLabel, type TvEntry, type TvRoute, type TvSection } from "./nav";
import { TvNotice } from "./parts";
import { setTvOffline, tvTrackArt } from "./library";
import { TvBackdrop } from "./TvBackdrop";
import { useTvPlayer } from "./player";
import { TvCollectionPage } from "./TvCollection";
import { TvAmbient } from "./TvAmbient";
import { TvConnect } from "./TvConnect";
import { TvDiscover } from "./TvDiscover";
import { TvMusicMap, TvMusicUniverse } from "./TvExplore";
import { TvHome } from "./TvHome";
import { TvLibrary } from "./TvLibrary";
import { TvNowPlaying } from "./TvNowPlaying";
import { TvRoom } from "./TvRoom";
import { TvQueue } from "./TvQueue";
import { resetTvSearch, TvSearch } from "./TvSearch";
import { TvSettings } from "./TvSettings";
import { TvStrip } from "./TvStrip";
import { TvProviderPage, TvStreaming } from "./TvStreaming";
import "./tv.css";
import { useUpdateNews, useVersions } from "../versions";

const sections: { id: TvSection; Icon: typeof Home }[] = [
  { id: "home", Icon: Home },
  { id: "search", Icon: Search },
  { id: "library", Icon: Library },
  { id: "discover", Icon: Sparkles },
  { id: "streaming", Icon: Radio },
  { id: "ambient", Icon: Waves },
  { id: "queue", Icon: ListMusic },
  { id: "settings", Icon: Settings },
];

const railId = (section: TvSection) => `tv-rail-${section}`;

function sectionOf(stack: TvEntry[]): TvSection {
  const root = stack[0]?.route.name;
  return sections.find((s) => s.id === root)?.id ?? "home";
}

/** Stands for "the page's starting point" when a section has no remembered item. */
const PAGE_DEFAULT = "page-default";

/** Focus an element once it has mounted. Pages load asynchronously, so retry briefly. */
function focusWhenReady(id: string | undefined, done: () => void) {
  if (!id) return () => {};
  let frame = 0;
  let tries = 0;
  const attempt = () => {
    const el =
      id === PAGE_DEFAULT
        ? document.querySelector<HTMLElement>(".tv-main [data-tv-default]:not(:disabled)")
        : document.getElementById(id);
    if (el) {
      done();
      el.focus({ preventScroll: true });
      el.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "instant" });
    } else if (++tries < 120) frame = requestAnimationFrame(attempt);
    else done();
  };
  frame = requestAnimationFrame(attempt);
  return () => cancelAnimationFrame(frame);
}

/** In place of a page that failed. The remote needs something to hold on to. */
function TvFailure({ onRetry }: { onRetry: () => void }) {
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => button.current?.focus(), []);
  return (
    <div className="tv-page" role="alert">
      <h1 className="tv-page__title">This page stopped working</h1>
      <p className="tv-hint">Music keeps playing. Try again, or press Back.</p>
      <div>
        <button ref={button} type="button" className="tv-pill" data-tv-default onClick={onRetry}>
          Try again
        </button>
      </div>
    </div>
  );
}

export function TvApp() {
  const { playback, problem } = useTvPlayer();
  const [session, setSession] = useState<ServerInfo | null | undefined>(undefined);
  const [changingMode, setChangingMode] = useState(false);
  const [device] = useState(() => new DeviceStore());
  const [deviceOnly, setDeviceOnly] = useState(() => {
    try {
      return localStorage.getItem("tonearm.deviceOnly") === "true";
    } catch {
      return false;
    }
  });
  const chooseDeviceOnly = (value: boolean) => {
    setDeviceOnly(value);
    try {
      localStorage.setItem("tonearm.deviceOnly", String(value));
    } catch {
      /* Optional on restricted TVs. */
    }
  };
  const usingDevice = session?.offlineMode || (session === null && deviceOnly);
  useEffect(() => (usingDevice ? device.start() : undefined), [device, usingDevice]);
  // A new account or library starts from an empty UI. Late replies for the
  // previous one land in unmounted components and are dropped.
  const [epoch, setEpoch] = useState(0);
  const [stack, setStack] = useState<TvEntry[]>([{ route: { name: "home" } }]);
  const [message, setMessage] = useState<string | null>(null);
  const lastFocus = useRef<Partial<Record<TvSection, string | undefined>>>({});
  // Start on the page, not the rail, once its first item has loaded.
  const restore = useRef<string | undefined>(PAGE_DEFAULT);

  useEffect(() => {
    let live = true;
    server.status().then(
      (info) => live && setSession(info),
      () => live && setSession(null),
    );
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    if (!message) return;
    const timer = setTimeout(() => setMessage(null), 3000);
    return () => clearTimeout(timer);
  }, [message]);

  useSceneNotices(setMessage);
  const { mismatch } = useVersions(!!session && !session.offlineMode);
  const [news, setNews] = useState<string | null>(null);
  useUpdateNews(setNews);
  // Keep the rejoin window current even when the listener is browsing.
  const { station } = useTuner();
  const currentId = playback?.current?.id;
  const nextId = playback?.next?.id;
  useEffect(() => {
    if (station && currentId !== undefined)
      tunerStore.hear(nextId === undefined ? [currentId] : [currentId, nextId]);
  }, [station, currentId, nextId]);
  useEffect(
    () =>
      tunerStore.onProblem((text, station) =>
        setMessage(station ? `${station.name} stopped: ${text}` : text),
      ),
    [],
  );

  const top = stack.at(-1) ?? { route: { name: "home" } };
  const section = sectionOf(stack);
  const scope = session && !session.offlineMode ? "server" : "device";

  useLayoutEffect(() => {
    const id = restore.current;
    // While the new page loads it has nothing to focus, and the remote would fall back to the
    // rail (opening it) or the strip. Keep both out of reach until the page's cursor is in place.
    const settle = (waiting: boolean) => {
      for (const el of document.querySelectorAll<HTMLElement>(".tv-rail, .tv-strip"))
        el.inert = waiting;
    };
    if (id) settle(true);
    const cancel = focusWhenReady(id, () => {
      if (restore.current === id) restore.current = undefined;
      settle(false);
    });
    return () => {
      cancel();
      settle(false);
    };
  }, [stack]);

  const focused = () => {
    const el = document.activeElement;
    return el instanceof HTMLElement && el.id && !el.closest(".tv-rail") ? el.id : undefined;
  };

  const push = useCallback((route: TvRoute) => {
    const focus = focused();
    restore.current = PAGE_DEFAULT;
    setStack((s) => {
      const last = s.at(-1);
      return last ? [...s.slice(0, -1), { ...last, focus }, { route }] : [{ route }];
    });
  }, []);

  const remember = useCallback((offset: number) => {
    setStack((s) => {
      const last = s.at(-1);
      if (!last || last.offset === offset) return s;
      return [...s.slice(0, -1), { ...last, offset }];
    });
  }, []);

  const back = () => {
    if (stack.length > 1) {
      restore.current = stack.at(-2)?.focus;
      setStack(stack.slice(0, -1));
    } else {
      restore.current = lastFocus.current.home ?? PAGE_DEFAULT;
      setStack([{ route: { name: "home" } }]);
    }
  };
  const canGoBack = stack.length > 1 || section !== "home";
  useTvBack(canGoBack && !!(session || deviceOnly), back);

  const open = (next: TvSection) => {
    if (next === section && stack.length === 1) return;
    lastFocus.current[section] = focused() ?? lastFocus.current[section];
    restore.current = lastFocus.current[next] ?? PAGE_DEFAULT;
    setStack([{ route: { name: next } }]);
  };

  const toggleOffline = async () => {
    if (!session || changingMode) return;
    const offlineMode = !session.offlineMode;
    setMessage(null);
    setChangingMode(true);
    try {
      await setTvOffline(session, offlineMode);
      // A late save must never restore a signed-out account. The two
      // libraries have different IDs, search results and focus targets.
      setSession((current) => (current === session ? { ...session, offlineMode } : current));
      resetTvSearch();
      lastFocus.current = {};
      restore.current = "tv-offline";
      setStack([{ route: { name: "settings" } }]);
    } catch (e) {
      setMessage(errorText(e));
    } finally {
      setChangingMode(false);
    }
  };

  const signOut = () => {
    void server.disconnect().finally(() => {
      tunerStore.reset();
      setSession(null);
      chooseDeviceOnly(false);
      setEpoch((e) => e + 1);
      resetTvSearch();
      lastFocus.current = {};
      setStack([{ route: { name: "home" } }]);
    });
  };

  const value = useMemo<TvContextValue>(
    () => ({ scope, playback, push, remember, offset: top.offset ?? 0, say: setMessage }),
    [scope, playback, push, remember, top.offset],
  );

  if (session === undefined) {
    return <main className="tv tv--loading" aria-busy="true" />;
  }

  if (!session && !deviceOnly) {
    return (
      <TvConnect
        key={epoch}
        onConnected={(info) => {
          chooseDeviceOnly(false);
          setSession(info);
          setEpoch((e) => e + 1);
        }}
        onDeviceLibrary={() => {
          chooseDeviceOnly(true);
          restore.current = PAGE_DEFAULT;
          setStack([{ route: { name: "home" } }]);
          setEpoch((e) => e + 1);
        }}
      />
    );
  }

  const route = top.route;
  const page = (() => {
    switch (route.name) {
      case "home":
        return <TvHome session={session} />;
      case "search":
        return <TvSearch />;
      case "library":
        return <TvLibrary session={session} />;
      case "discover":
        return <TvDiscover />;
      case "map":
        return <TvMusicMap />;
      case "universe":
        return <TvMusicUniverse />;
      case "streaming":
        return <TvStreaming session={session} onSettings={() => open("settings")} />;
      case "ambient":
        return <TvAmbient />;
      case "queue":
        return <TvQueue />;
      case "settings":
        return (
          <TvSettings
            session={session}
            onSignOut={signOut}
            onToggleOffline={() => void toggleOffline()}
            changingMode={changingMode}
          />
        );
      case "collection":
        return <TvCollectionPage collection={route.collection} header={route.header} />;
      case "provider":
        return <TvProviderPage place={route.place} />;
      case "now":
        return <TvNowPlaying onBack={back} />;
      case "room":
        return <TvRoom onBack={back} />;
    }
  })();
  const fullScreen = route.name === "now" || route.name === "room";

  return (
    <TvProvider value={value}>
      {!fullScreen && <TvBackdrop playing={tvTrackArt(playback?.current, "list")} page={route} />}
      <div className="tv" data-full={fullScreen || undefined} key={`${epoch}-${scope}`}>
        {/* `app-scroll` tells the remote to keep Up and Down inside the page, so a
            move between rows never jumps across to the rail. */}
        <main className="tv-main app-scroll" key={stack.length + route.name}>
          {session?.offlineMode && !fullScreen && route.name === "home" && (
            <TvNotice>Offline mode is on. Play downloads or music stored on this TV.</TvNotice>
          )}
          {!fullScreen && route.name === "home" && (mismatch || news) && (
            <TvNotice>
              {mismatch ?? `Tonearm ${news} is available. See Settings → New versions.`}
            </TvNotice>
          )}
          {problem && <TvNotice>Playback isn’t available: {problem}</TvNotice>}
          <ErrorBoundary resetKey={route} fallback={(retry) => <TvFailure onRetry={retry} />}>
            <DeviceStoreProvider value={usingDevice ? device : null}>{page}</DeviceStoreProvider>
          </ErrorBoundary>
        </main>
        {/* After the page in the DOM, so when the remote loses focus and falls back to the
            first control, it lands on the page instead of opening the rail. */}
        {!fullScreen && (
          <nav
            className="tv-rail"
            aria-label="Sections"
            onFocus={(e) => {
              // Entering the rail from the page lands on the current section, like
              // other TV apps, rather than on whichever item is level with the cursor.
              const from = e.relatedTarget;
              if (from instanceof Node && e.currentTarget.contains(from)) return;
              const current = document.getElementById(railId(section));
              // After the remote has finished marking the item it moved to, or it marks that
              // one again and the ring and the real focus part ways.
              if (current && current !== e.target)
                queueMicrotask(() => current.focus({ preventScroll: true }));
            }}
          >
            {sections.map(({ id, Icon }, i) => (
              <button
                key={id}
                type="button"
                id={railId(id)}
                data-tv-up={railId(sections[i - 1]?.id ?? id)}
                data-tv-down={railId(sections[i + 1]?.id ?? id)}
                className="tv-rail__item"
                aria-current={id === section ? "page" : undefined}
                onClick={() => open(id)}
              >
                <Icon aria-hidden="true" size={22} />
                <span className="tv-rail__label">{sectionLabel[id]}</span>
              </button>
            ))}
          </nav>
        )}
        {!fullScreen && playback?.current && (
          <TvStrip playback={playback} onOpen={() => push({ name: "now" })} />
        )}
        <div className="tv-toast" role="status" aria-live="polite">
          {message}
        </div>
      </div>
    </TvProvider>
  );
}
