/** The library source picker, the server's connection status, and music on this device. */
import { useEffect, useState, type ReactNode } from "react";
import {
  Button,
  Checkbox,
  Dialog,
  EmptyState,
  Glass,
  IconButton,
  NavItem,
  Progress,
} from "@tonearm/design";
import {
  CloudOff,
  FolderPlus,
  HardDrive,
  LogIn,
  LogOut,
  Radio,
  RefreshCw,
  Server,
  Settings as SettingsIcon,
  ShieldAlert,
  Trash2,
  Waves,
} from "lucide-react";
import { useDownloadStore } from "./downloads";
import type { ServerInfo } from "./bridge";
import { useConnection, useConnectionMonitor, type ConnectionState } from "./connection";
import { deviceTrackCount, useDevice, useDeviceStore, type DeviceFolder } from "./device";
import { useMediaQuery } from "./useMediaQuery";

/** Matches the design system's icon-rail sidebar (components.css, App shell). */
export const sidebarRailQuery =
  "(min-width: 761px) and (max-width: 1100px), (min-width: 761px) and (max-height: 560px)";

export type SourceChoice = "server" | "device" | "streaming";

const host = (url: string) => url.replace(/^https?:\/\//, "");

/** Server · This device · Streaming; the accent marks the selected one. */
export function SourcePicker({
  value,
  onChange,
  streaming = false,
}: {
  value: SourceChoice;
  onChange: (next: SourceChoice) => void;
  /** Offers the Streaming library (YouTube Music and TuneIn); only the library has it. */
  streaming?: boolean;
}) {
  return (
    <div className="app-source-picker" role="group" aria-label="Library source">
      <Button
        size="sm"
        variant="ghost"
        icon={<Server size={16} />}
        aria-pressed={value === "server"}
        onClick={() => onChange("server")}
      >
        Server
      </Button>
      <Button
        size="sm"
        variant="ghost"
        icon={<HardDrive size={16} />}
        aria-pressed={value === "device"}
        onClick={() => onChange("device")}
      >
        This device
      </Button>
      {streaming && (
        <Button
          size="sm"
          variant="ghost"
          icon={<Radio size={16} />}
          aria-pressed={value === "streaming"}
          onClick={() => onChange("streaming")}
        >
          Streaming
        </Button>
      )}
    </div>
  );
}

/** The current time, ticking every second while `active`. */
function useNow(active: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    const tick = () => setNow(Date.now());
    const first = setTimeout(tick, 0);
    const t = setInterval(tick, 1000);
    return () => {
      clearTimeout(first);
      clearInterval(t);
    };
  }, [active]);
  return now;
}

/** "Trying again in 20 s", or "Checking…" while a check runs. */
export function retryText(s: ConnectionState, now: number): string {
  if (s.checking) return "Checking…";
  if (s.nextCheck === null) return "";
  const seconds = Math.max(1, Math.ceil((s.nextCheck - now) / 1000));
  return seconds >= 60 ? "Trying again in 1 min" : `Trying again in ${seconds} s`;
}

export function lastSeenText(lastSeen: number | null, now: number): string {
  if (lastSeen === null) return "Not reached since the app started";
  const minutes = Math.floor((now - lastSeen) / 60_000);
  if (minutes < 1) return "Last reached less than a minute ago";
  if (minutes < 60) return `Last reached ${minutes} min ago`;
  return `Last reached at ${new Date(lastSeen).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
}

function TryNow({ size = "md" }: { size?: "sm" | "md" }) {
  const monitor = useConnectionMonitor();
  const s = useConnection();
  const store = useDownloadStore();
  return (
    <Button
      size={size}
      icon={<RefreshCw size={16} />}
      disabled={s.checking}
      onClick={() =>
        s.offlineMode ? store.setSettings({ offlineMode: false }) : void monitor?.tryNow()
      }
    >
      {s.offlineMode ? "Go online" : "Try now"}
    </Button>
  );
}

/** The sidebar footer on desktop: who is signed in where, or that the server is away. */
export function AccountFooter({
  info,
  onDisconnect,
  onConnect,
}: {
  info: ServerInfo | null;
  onDisconnect: () => void;
  /** Without a server: opens the Connect screen. */
  onConnect: () => void;
}) {
  const s = useConnection();
  const now = useNow(s.status === "offline" && !s.offlineMode);
  const store = useDownloadStore();
  const monitor = useConnectionMonitor();
  // Mid-size windows show the sidebar as an icon rail (see the design CSS).
  const rail = useMediaQuery(sidebarRailQuery);
  if (rail) {
    const where = info ? host(info.url) : "";
    return (
      <div className="app-account app-account--rail" data-status={s.status}>
        {!info ? (
          <NavItem icon={<LogIn size={18} />} label="Connect to a server" onSelect={onConnect} />
        ) : s.status === "offline" ? (
          <NavItem
            icon={<CloudOff size={18} />}
            label={`Offline · showing downloads. ${s.offlineMode ? "Go online" : retryText(s, now) || "Try now"}`}
            onSelect={() =>
              s.offlineMode ? store.setSettings({ offlineMode: false }) : void monitor?.tryNow()
            }
          />
        ) : s.status === "signedOut" ? (
          <NavItem
            icon={<LogIn size={18} />}
            label={`Signed out of ${where}. Sign in again`}
            onSelect={onDisconnect}
          />
        ) : null}
        {info && !info.checkCertificate && (
          <span className="app-account__warning" title="Certificate not checked">
            <ShieldAlert size={16} aria-label="Certificate not checked" />
          </span>
        )}
        {info && (
          <NavItem
            icon={<LogOut size={18} />}
            label={`Disconnect from ${where} (${info.username})`}
            onSelect={onDisconnect}
          />
        )}
      </div>
    );
  }
  if (!info)
    return (
      <div className="app-account">
        <span className="ta-secondary">No server · music on this device</span>
        <NavItem icon={<LogIn size={18} />} label="Connect to a server" onSelect={onConnect} />
      </div>
    );
  return (
    <div className="app-account" data-status={s.status}>
      {s.status === "offline" ? (
        <div className="app-account__offline" role="status">
          <span className="app-account__state">
            <CloudOff size={14} aria-hidden="true" /> Offline · showing downloads
          </span>
          <span className="ta-secondary">{retryText(s, now)}</span>
          <TryNow size="sm" />
        </div>
      ) : s.status === "signedOut" ? (
        <div className="app-account__offline" role="status">
          <span className="app-account__state">Signed out of {host(info.url)}</span>
          <Button size="sm" icon={<LogIn size={16} />} onClick={onDisconnect}>
            Sign in again
          </Button>
        </div>
      ) : (
        <span className="ta-secondary">
          {info.username} · {host(info.url)}
        </span>
      )}
      {!info.checkCertificate && (
        <span className="app-account__warning">
          <ShieldAlert size={14} aria-hidden="true" /> Certificate not checked
        </span>
      )}
      <NavItem icon={<LogOut size={18} />} label="Disconnect" onSelect={onDisconnect} />
    </div>
  );
}

/** Phones: an Offline pill in the Library header that opens the connection sheet. */
export function ConnectionPill({
  info,
  onDisconnect,
  onSettings,
}: {
  info: ServerInfo;
  onDisconnect: () => void;
  onSettings: () => void;
}) {
  const s = useConnection();
  const [open, setOpen] = useState(false);
  const now = useNow(open && s.status === "offline" && !s.offlineMode);
  if (s.status !== "offline" && s.status !== "signedOut") return null;
  const offline = s.status === "offline";
  return (
    <>
      <Button
        size="sm"
        className="app-offline-pill"
        icon={<CloudOff size={14} />}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        {offline ? "Offline" : "Signed out"}
      </Button>
      <Dialog
        open={open}
        onClose={() => setOpen(false)}
        title={offline ? "Offline" : "Signed out"}
        variant="sheet"
        swipeToClose
      >
        <div className="app-connection-sheet">
          {s.offlineMode ? (
            <p>Offline mode is on. You can play downloads and music on this device.</p>
          ) : offline ? (
            <>
              <p>
                Can&apos;t reach {host(info.url)}. The library shows what you downloaded until it
                answers again.
              </p>
              <p className="ta-secondary">
                {lastSeenText(s.lastSeen, now)}
                {s.checking || s.nextCheck !== null ? ` · ${retryText(s, now)}` : ""}
              </p>
            </>
          ) : (
            <p>{host(info.url)} no longer accepts this session. Sign in again to use it.</p>
          )}
          <div className="app-connection-sheet__actions">
            {offline ? (
              <TryNow />
            ) : (
              <Button variant="primary" icon={<LogIn size={16} />} onClick={onDisconnect}>
                Sign in again
              </Button>
            )}
            <Button
              variant="ghost"
              icon={<SettingsIcon size={16} />}
              onClick={() => {
                setOpen(false);
                onSettings();
              }}
            >
              Server settings
            </Button>
            {offline && (
              <Button variant="ghost" icon={<LogOut size={16} />} onClick={onDisconnect}>
                Disconnect
              </Button>
            )}
          </div>
        </div>
      </Dialog>
    </>
  );
}

/** "Back online" for a few seconds after the server returns. */
export function useBackOnline(): ReactNode {
  const { status } = useConnection();
  const [previous, setPrevious] = useState(status);
  const [shown, setShown] = useState(false);
  if (status !== previous) {
    setPrevious(status);
    if (previous === "offline" && status === "online") setShown(true);
  }
  useEffect(() => {
    if (!shown) return;
    const t = setTimeout(() => setShown(false), 4000);
    return () => clearTimeout(t);
  }, [shown]);
  return shown ? (
    <p className="app-source-notice" role="status">
      Back online
    </p>
  ) : null;
}

/** "Scanning… 1,204 tracks" while the device index grows. */
export function ScanNotice() {
  const { scan } = useDevice();
  if (!scan) return null;
  return (
    <p className="app-source-notice" role="status">
      <RefreshCw size={14} aria-hidden="true" className="app-spin" /> Scanning…{" "}
      <span className="ta-data">{scan.found.toLocaleString()}</span>{" "}
      {scan.found === 1 ? "track" : "tracks"}
    </p>
  );
}

/** What the device library shows before it has music, or null once it does. */
/** `onAmbient`: ambient sound needs no folders, so the empty library offers it. */
export function useDeviceEmpty(onAmbient?: () => void): ReactNode {
  const s = useDevice();
  const store = useDeviceStore();
  if (!s.loaded) return null;
  if (s.unavailable)
    return (
      <EmptyState
        icon={<HardDrive size={22} />}
        title="Music on this device isn't available yet"
        body="This version of the app can't index folders on this device. Use the server library for now."
      />
    );
  if (s.folders.length > 0) return null;
  return (
    <EmptyState
      icon={<FolderPlus size={22} />}
      title="Add a folder with music"
      body="Choose the folders where your music is stored. Tonearm reads them here and never changes your files."
      action={
        <>
          <Button
            variant="primary"
            icon={<FolderPlus size={16} />}
            onClick={() => void store?.act({ kind: "addFolder" })}
          >
            Add folder
          </Button>
          {onAmbient && (
            <Button icon={<Waves size={16} />} onClick={onAmbient}>
              Play ambient sound
            </Button>
          )}
        </>
      }
    />
  );
}

function scannedText(f: DeviceFolder): string {
  if (f.scanning) return "Scanning…";
  if (f.scannedAt === null) return "Not scanned yet";
  return `Scanned ${new Date(f.scannedAt).toLocaleDateString([], { day: "numeric", month: "short" })}`;
}

/** Settings → Music on this device. */
function AnalysisProgress({
  running,
  pending,
  total,
}: {
  running: boolean;
  pending: number;
  total: number;
}) {
  if (!pending) return <p className="ta-secondary">All music on this device is analysed.</p>;
  // Files that can't be measured can leave more waiting than the library counts.
  const done = Math.max(0, total - pending);
  return (
    <>
      <Progress label="Analysing music" value={total ? done / total : undefined} />
      <p className="ta-secondary" role="status">
        {running ? "Analysing" : "Waiting to analyse"} · {pending.toLocaleString()}{" "}
        {pending === 1 ? "track" : "tracks"} left
      </p>
    </>
  );
}

export function DeviceFoldersSection() {
  const s = useDevice();
  const store = useDeviceStore();
  const tracks = deviceTrackCount(s);
  return (
    <Glass as="section" className="app-dl-settings" aria-labelledby="device-music-title">
      <h2 id="device-music-title" className="ta-title">
        Music on this device
      </h2>
      {s.unavailable ? (
        <p className="ta-secondary">This version of the app can&apos;t index folders yet.</p>
      ) : (
        <>
          <p className="ta-secondary">
            {s.folders.length === 0
              ? "Choose the folders where your music is stored. Files are read, never changed."
              : `${s.folders.length.toLocaleString()} ${s.folders.length === 1 ? "folder" : "folders"} · ${tracks.toLocaleString()} ${tracks === 1 ? "track" : "tracks"}`}
          </p>
          {s.folders.length > 0 && (
            <ul className="app-device-folders" aria-label="Music folders">
              {s.folders.map((f) => (
                <li key={f.id}>
                  <div className="app-device-folders__text">
                    <span className="app-device-folders__name">{f.name}</span>
                    <span className="ta-tertiary">{f.location}</span>
                    <span className="ta-secondary">
                      <span className="ta-data">{f.trackCount.toLocaleString()}</span>{" "}
                      {f.trackCount === 1 ? "track" : "tracks"} · {scannedText(f)}
                    </span>
                    {!!f.issueCount && (
                      <details className="app-scan-issues">
                        <summary>
                          Couldn’t read {f.issueCount.toLocaleString()}{" "}
                          {f.issueCount === 1 ? "file" : "files"}
                        </summary>
                        <ul>
                          {f.issues?.map((issue) => (
                            <li key={issue.path}>
                              <span>{issue.path}</span>
                              <span className="ta-secondary">{issue.message}</span>
                            </li>
                          ))}
                        </ul>
                        {f.issueCount > (f.issues?.length ?? 0) && (
                          <span className="ta-secondary">
                            Showing the first {f.issues?.length ?? 0} files.
                          </span>
                        )}
                      </details>
                    )}
                  </div>
                  <IconButton
                    size="sm"
                    label={`Scan ${f.name} again`}
                    icon={<RefreshCw size={16} />}
                    disabled={f.scanning}
                    onClick={() => void store?.act({ kind: "rescan", id: f.id })}
                  />
                  <IconButton
                    size="sm"
                    label={`Remove ${f.name}`}
                    icon={<Trash2 size={16} />}
                    onClick={() => void store?.act({ kind: "removeFolder", id: f.id })}
                  />
                </li>
              ))}
            </ul>
          )}
          {s.error && (
            <p className="app-error" role="alert">
              {s.error}
            </p>
          )}
          <Button
            icon={<FolderPlus size={16} />}
            onClick={() => void store?.act({ kind: "addFolder" })}
          >
            Add folder
          </Button>
          {s.discovery && (
            <div className="app-device-analysis">
              <Checkbox
                label="Analyse music for Discover"
                hint="Measures tempo, key and energy for better mixes. Reading the whole library can take a while and use extra battery. The results stay on this device."
                checked={s.discovery.enabled}
                onChange={(e) => void store?.act({ kind: "discovery", enabled: e.target.checked })}
              />
              {s.discovery.enabled && <AnalysisProgress {...s.discovery} total={tracks} />}
              {!s.discovery.enabled && s.discovery.pending < tracks && tracks > 0 && (
                <p className="ta-tertiary">
                  {(tracks - s.discovery.pending).toLocaleString()} of {tracks.toLocaleString()}{" "}
                  tracks are already analysed. Discover keeps using them.
                </p>
              )}
            </div>
          )}
          {s.folders.length > 0 && (
            <p className="ta-tertiary">Removing a folder only removes it from Tonearm.</p>
          )}
        </>
      )}
    </Glass>
  );
}

/** Settings → Server, when the app is used without one. */
export function ConnectServerSection({ onConnect }: { onConnect: () => void }) {
  return (
    <Glass as="section" className="app-dl-settings" aria-labelledby="server-title">
      <h2 id="server-title" className="ta-title">
        Server
      </h2>
      <p className="ta-secondary">
        Connect a Tonearm server to browse, stream and download its library.
      </p>
      <Button icon={<LogIn size={16} />} onClick={onConnect}>
        Connect to a server
      </Button>
    </Glass>
  );
}
