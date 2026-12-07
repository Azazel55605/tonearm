import { useEffect, useState, type ReactNode } from "react";
import { Activity, AudioLines, FolderOpen, Settings, Speaker, Users } from "lucide-react";
import {
  AmbientBackdrop,
  AppShell,
  EmptyState,
  Glass,
  NavItem,
  Sidebar,
  StatusBadge,
  generatedCover,
} from "@tonearm/design";
import { fetchHealth, type HealthState } from "./health";

type Page = "overview" | "folders" | "scans" | "users" | "devices" | "settings";

interface PageInfo {
  id: Page;
  label: string;
  icon: ReactNode;
}

const OVERVIEW: PageInfo = { id: "overview", label: "Overview", icon: <Activity size={18} /> };

const PAGES: PageInfo[] = [
  OVERVIEW,
  { id: "folders", label: "Library folders", icon: <FolderOpen size={18} /> },
  { id: "scans", label: "Scans", icon: <AudioLines size={18} /> },
  { id: "users", label: "Users", icon: <Users size={18} /> },
  { id: "devices", label: "Devices", icon: <Speaker size={18} /> },
  { id: "settings", label: "Settings", icon: <Settings size={18} /> },
];

function Overview() {
  const [health, setHealth] = useState<HealthState>({ kind: "loading" });
  useEffect(() => {
    let live = true;
    void fetchHealth().then((h) => live && setHealth(h));
    return () => {
      live = false;
    };
  }, []);
  return (
    <Glass className="admin-card" aria-live="polite">
      <span className="ta-label">Server</span>
      {health.kind === "loading" && <p className="ta-secondary">Checking…</p>}
      {health.kind === "ok" && (
        <>
          <p className="ta-title">Running</p>
          <p className="ta-data ta-secondary">Version {health.health.version}</p>
        </>
      )}
      {health.kind === "error" && (
        <>
          <StatusBadge status="problem" label="Not reachable" />
          <p className="ta-secondary">{health.message}</p>
        </>
      )}
    </Glass>
  );
}

export function App() {
  const [page, setPage] = useState<Page>("overview");
  const current = PAGES.find((p) => p.id === page) ?? OVERVIEW;
  return (
    <>
      <AmbientBackdrop src={generatedCover("tonearm-server")} />
      <AppShell
        sidebar={
          <Sidebar label="Server" header={<span className="admin-wordmark">Tonearm</span>}>
            {PAGES.map((p) => (
              <NavItem
                key={p.id}
                icon={p.icon}
                label={p.label}
                active={p.id === page}
                onSelect={() => setPage(p.id)}
              />
            ))}
          </Sidebar>
        }
      >
        <header className="admin-head">
          <span className="ta-label">Server</span>
          <h1 className="ta-headline">{current.label}</h1>
        </header>
        {page === "overview" ? (
          <Overview />
        ) : (
          <EmptyState
            icon={current.icon}
            title={`${current.label} isn't available yet`}
            body="This server version only reports its health. Library management arrives in the next release."
          />
        )}
      </AppShell>
    </>
  );
}
