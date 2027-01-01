import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  Activity,
  Cast,
  AudioLines,
  AudioWaveform,
  FolderOpen,
  Ellipsis,
  House,
  LogOut,
  QrCode,
  Radio,
  Settings,
  Users as UsersIcon,
  TriangleAlert,
  Lock,
} from "lucide-react";
import {
  AmbientBackdrop,
  AppShell,
  Button,
  Dialog,
  EmptyState,
  ErrorBoundary,
  MaterialSettings,
  NavItem,
  NowStreaming,
  Sidebar,
  TabBar,
  TabItem,
  TextField,
  generatedCover,
  type StreamSession,
} from "@tonearm/design";
import { ApiError, api, type Me, errorMessage } from "./api";
import { Library } from "./pages/Library";
import { Overview } from "./pages/Overview";
import { Providers } from "./pages/Providers";
import { LibraryFolders } from "./pages/LibraryFolders";
import { Scans } from "./pages/Scans";
import { SignIn } from "./pages/SignIn";
import { Users } from "./pages/Users";

import { HomeAssistant } from "./pages/HomeAssistant";
import { MusicCards } from "./pages/MusicCards";
import { Backups } from "./pages/Backups";
import { CastDevices } from "./pages/CastDevices";
import { Moves } from "./pages/Moves";
import { TraceDialog, type Trace } from "./pages/TraceDialog";
import { useMediaQuery } from "./useMediaQuery";
import { usePage, type Page } from "./usePage";
import { pollWhileVisible } from "./poll";
import { findPlaces, showPlace, type Place } from "./adminSearch";

interface PageInfo {
  id: Page;
  label: string;
  icon: ReactNode;
}

const PAGES: PageInfo[] = [
  { id: "overview", label: "Overview", icon: <Activity size={18} /> },
  { id: "library", label: "Library", icon: <FolderOpen size={18} /> },
  { id: "scans", label: "Folders & scans", icon: <AudioLines size={18} /> },
  { id: "providers", label: "Providers", icon: <AudioWaveform size={18} /> },
  { id: "users", label: "Users", icon: <UsersIcon size={18} /> },
  { id: "streaming", label: "Now streaming", icon: <Radio size={18} /> },
  { id: "receivers", label: "Cast receivers", icon: <Cast size={18} /> },
  { id: "cards", label: "Music cards", icon: <QrCode size={18} /> },
  { id: "integrations", label: "Integrations", icon: <House size={18} /> },
  { id: "settings", label: "Settings", icon: <Settings size={18} /> },
];

/** Phones in either orientation get the tab bar; tablets and computers the sidebar. */
const COMPACT = "(max-width: 760px), (max-height: 500px)";

/** On phones these get their own tab; the rest sit under More. */
const TABS: { id: Page; label: string }[] = [
  { id: "overview", label: "Overview" },
  { id: "library", label: "Library" },
  { id: "streaming", label: "Streaming" },
];

/** Everyone listening, as apps report it; refreshed every few seconds. */
function LiveStreams() {
  const [sessions, setSessions] = useState<StreamSession[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [trace, setTrace] = useState<Trace | null>(null);
  const send = (id: string, command: "pause" | "stop") => {
    api.streamCommand(id, command).then(
      () =>
        setSessions((list) =>
          (list ?? []).map((s) =>
            s.id === id && command === "pause" ? { ...s, state: "paused" as const } : s,
          ),
        ),
      (e: unknown) => setError(errorMessage(e)),
    );
  };
  useEffect(() => {
    let live = true;
    const load = () =>
      api.streams().then(
        (s) => {
          if (!live) return;
          setSessions(s);
          setError(null);
        },
        (e: unknown) => {
          if (live) setError(errorMessage(e));
        },
      );
    const stop = pollWhileVisible(load, 3000);
    return () => {
      live = false;
      stop();
    };
  }, []);
  return (
    <div className="admin-stack">
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {sessions && (
        <>
          <NowStreaming
            sessions={sessions}
            onPause={(id) => send(id, "pause")}
            onStop={(id) => send(id, "stop")}
            onShowTimeline={(id) => {
              const s = sessions.find((x) => x.id === id);
              if (s?.traceId)
                setTrace({ session: s.traceId, name: `${s.user} on ${s.client.device}` });
            }}
          />
          {sessions.length > 0 && (
            <p className="admin-note">
              Pause and Stop reach the app within a few seconds, with its next report.
            </p>
          )}
        </>
      )}
      <TraceDialog trace={trace} onClose={() => setTrace(null)} />
    </div>
  );
}

/** List items: a search over every page, and its results in place of the page list while something is typed. */
function PageSearch({
  children,
  onOpen,
}: {
  /** The page list. */
  children: ReactNode;
  onOpen: (place: Place) => void;
}) {
  const [query, setQuery] = useState("");
  const found = findPlaces(query, PAGES);
  const open = (place: Place) => {
    setQuery("");
    onOpen(place);
  };
  return (
    <>
      <li>
        <form
          role="search"
          className="admin-search"
          onSubmit={(e) => {
            e.preventDefault();
            if (found[0]) open(found[0]);
          }}
        >
          <TextField
            label="Search the admin"
            hideLabel
            type="search"
            placeholder="Search"
            autoComplete="off"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key !== "Escape" || !query) return;
              // Clears the search first; the next press closes the sheet.
              e.preventDefault();
              e.stopPropagation();
              setQuery("");
            }}
          />
        </form>
      </li>
      {!query.trim() ? (
        children
      ) : found.length ? (
        found.map((place) => {
          const page = PAGES.find((p) => p.id === place.page);
          return (
            <li key={`${place.page}-${place.label}`}>
              <button type="button" className="admin-search__result" onClick={() => open(place)}>
                <span aria-hidden="true">{page?.icon}</span>
                <span>
                  <span>{place.label}</span>
                  {page && page.label !== place.label && (
                    <span className="ta-secondary">{page.label}</span>
                  )}
                </span>
              </button>
            </li>
          );
        })
      ) : (
        <li className="admin-search__none ta-secondary">Nothing matches “{query.trim()}”.</li>
      )}
    </>
  );
}

type Session =
  | { kind: "loading" }
  | { kind: "setup" }
  | { kind: "signed-out" }
  | { kind: "signed-in"; me: Me }
  | { kind: "error"; message: string };

export function App() {
  const [session, setSession] = useState<Session>({ kind: "loading" });
  const [page, setPage] = usePage();
  const [more, setMore] = useState(false);
  const compact = useMediaQuery(COMPACT);
  const searching = useRef<(() => void) | undefined>(undefined);
  useEffect(() => () => searching.current?.(), []);
  const openPlace = (place: Place) => {
    searching.current?.();
    setMore(false);
    setPage(place.page);
    if (PAGES.some((p) => p.id === place.page && p.label === place.label)) {
      window.scrollTo({ top: 0 });
      return;
    }
    // The page opens with the address, just after this.
    const wait = setTimeout(() => {
      searching.current = showPlace(place);
    }, 50);
    searching.current = () => clearTimeout(wait);
  };
  const current = PAGES.find((p) => p.id === page);
  const signedIn = session.kind === "signed-in";
  useEffect(() => {
    document.title = signedIn && current ? `${current.label} · Tonearm` : "Tonearm";
  }, [signedIn, current]);

  useEffect(() => {
    let live = true;
    void (async () => {
      try {
        const { needed } = await api.setupStatus();
        if (needed) return live && setSession({ kind: "setup" });
        const me = await api.me();
        if (live) setSession({ kind: "signed-in", me });
      } catch (err) {
        if (!live) return;
        if (err instanceof ApiError && err.status === 401) setSession({ kind: "signed-out" });
        else
          setSession({
            kind: "error",
            message: err instanceof ApiError ? err.message : "Something went wrong.",
          });
      }
    })();
    return () => {
      live = false;
    };
  }, []);

  const signOut = async () => {
    await api.logout().catch(() => {});
    setSession({ kind: "signed-out" });
    setPage("overview");
  };

  const backdrop = <AmbientBackdrop src={generatedCover("tonearm-server")} />;

  if (session.kind === "loading") return backdrop;
  if (session.kind === "error")
    return (
      <>
        {backdrop}
        <main className="admin-signin">
          <EmptyState
            icon={<TriangleAlert size={22} />}
            title="Can't open the admin"
            body={session.message}
          />
        </main>
      </>
    );
  if (session.kind === "setup" || session.kind === "signed-out")
    return (
      <>
        {backdrop}
        <SignIn
          setup={session.kind === "setup"}
          onSignedIn={(me) => setSession({ kind: "signed-in", me })}
        />
      </>
    );

  const { me } = session;
  if (me.role !== "admin")
    return (
      <>
        {backdrop}
        <main className="admin-signin">
          <EmptyState
            icon={<Lock size={22} />}
            title="This page is for admins"
            body={`You're signed in as ${me.username}. Play music from the Tonearm app; an admin can change your role.`}
            action={<Button onClick={() => void signOut()}>Sign out</Button>}
          />
        </main>
      </>
    );

  const head = (
    <header className="admin-head">
      <h1 className="ta-headline">{current?.label}</h1>
    </header>
  );
  const content = (
    <div key={page} className="ta-enter admin-page">
      <ErrorBoundary body="Something in it went wrong. The server and its music aren't affected.">
        {page === "overview" && <Overview onGo={setPage} />}
        {page === "library" && <Library onScan={() => setPage("scans")} />}
        {page === "providers" && <Providers userId={me.id} />}
        {page === "scans" && (
          <div className="admin-stack">
            <Moves />
            <Scans beside={<LibraryFolders />} />
          </div>
        )}
        {page === "users" && <Users me={me} />}
        {page === "streaming" && <LiveStreams />}
        {page === "receivers" && <CastDevices />}
        {page === "cards" && <MusicCards />}
        {page === "integrations" && <HomeAssistant />}
        {page === "settings" && (
          <div className="admin-columns">
            <MaterialSettings />
            <Backups />
          </div>
        )}
      </ErrorBoundary>
    </div>
  );

  if (compact) {
    const inMore = !TABS.some((t) => t.id === page);
    const go = (next: Page) => {
      setMore(false);
      setPage(next);
      window.scrollTo({ top: 0 });
    };
    return (
      <>
        {backdrop}
        <AppShell
          sidebar={null}
          compact={{
            className: "admin-mobile",
            mainClassName: "admin-mobile__main",
            dock: (
              <>
                <div className="admin-mobile__dock">
                  <TabBar label="Server">
                    {TABS.map((t) => (
                      <TabItem
                        key={t.id}
                        icon={PAGES.find((p) => p.id === t.id)?.icon}
                        label={t.label}
                        active={t.id === page}
                        onSelect={() => go(t.id)}
                      />
                    ))}
                    <TabItem
                      icon={<Ellipsis size={18} />}
                      label="More"
                      active={inMore}
                      onSelect={() => setMore(true)}
                    />
                  </TabBar>
                </div>
                <Dialog
                  open={more}
                  onClose={() => setMore(false)}
                  title="More"
                  variant="sheet"
                  swipeToClose
                  className="admin-more"
                >
                  <nav aria-label="More pages">
                    <ul role="list" className="ta-nav-list">
                      <PageSearch onOpen={openPlace}>
                        {PAGES.filter((p) => !TABS.some((t) => t.id === p.id)).map((p) => (
                          <NavItem
                            key={p.id}
                            icon={p.icon}
                            label={p.label}
                            active={p.id === page}
                            onSelect={() => go(p.id)}
                          />
                        ))}
                      </PageSearch>
                    </ul>
                  </nav>
                  <div className="admin-more__account">
                    <span className="admin-account ta-secondary">Signed in as {me.username}</span>
                    <ul role="list" className="ta-nav-list">
                      <NavItem
                        icon={<LogOut size={18} />}
                        label="Sign out"
                        onSelect={() => {
                          setMore(false);
                          void signOut();
                        }}
                      />
                    </ul>
                  </div>
                </Dialog>
              </>
            ),
          }}
        >
          {head}
          {content}
        </AppShell>
      </>
    );
  }

  return (
    <>
      {backdrop}
      <AppShell
        sidebar={
          <Sidebar
            label="Server"
            header={<span className="admin-wordmark">Tonearm</span>}
            footer={
              <>
                <span className="admin-account ta-secondary">Signed in as {me.username}</span>
                <ul role="list" className="ta-nav-list">
                  <NavItem
                    icon={<LogOut size={18} />}
                    label="Sign out"
                    onSelect={() => void signOut()}
                  />
                </ul>
              </>
            }
          >
            <PageSearch onOpen={openPlace}>
              {PAGES.map((p) => (
                <NavItem
                  key={p.id}
                  icon={p.icon}
                  label={p.label}
                  active={p.id === page}
                  onSelect={() => setPage(p.id)}
                />
              ))}
            </PageSearch>
          </Sidebar>
        }
      >
        {head}
        {content}
      </AppShell>
    </>
  );
}
