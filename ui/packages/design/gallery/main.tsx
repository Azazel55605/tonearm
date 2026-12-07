import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  Activity,
  AudioLines,
  Disc3,
  FolderOpen,
  HardDrive,
  Home,
  Library,
  ListMusic,
  Mic2,
  Plus,
  Radio,
  Search,
  Settings,
  Speaker,
  Users,
} from "lucide-react";
import "../src/styles/index.css";
import "./gallery.css";
import {
  AlbumCard,
  AlbumGrid,
  AmbientBackdrop,
  Button,
  Dialog,
  EmptyState,
  Glass,
  MiniPlayer,
  NavItem,
  NavSection,
  NowPlaying,
  PlayerBar,
  SignalPathPanel,
  Sidebar,
  StatusBadge,
  TabBar,
  TabItem,
  TrackList,
  TrackRow,
  generatedCover,
  glassSolid,
  tokens,
} from "../src";
import { albums, bitPerfectPath, modifiedPath, track, tracks } from "./data";

function Wordmark() {
  return (
    <span className="g-wordmark">
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
        <circle cx="10" cy="14" r="8" fill="none" stroke="currentColor" strokeOpacity="0.35" />
        <circle cx="10" cy="14" r="4.5" fill="none" stroke="currentColor" strokeOpacity="0.6" />
        <circle cx="10" cy="14" r="1.4" fill="currentColor" />
        <path d="M21 2 L14.5 12.5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
        <circle cx="21" cy="2.5" r="1.6" fill="currentColor" />
      </svg>
      Tonearm
    </span>
  );
}

function usePlayer() {
  const [playing, setPlaying] = useState(true);
  const [position, setPosition] = useState(96);
  const [volume, setVolume] = useState(72);
  return {
    playing,
    onPlayPause: () => setPlaying((p) => !p),
    position,
    onSeek: setPosition,
    volume,
    onVolume: setVolume,
  };
}

function DesktopFrame({ onOpenSignal }: { onOpenSignal: () => void }) {
  const player = usePlayer();
  return (
    <div className="g-frame g-frame--desktop">
      <AmbientBackdrop src={track.artUrl} contained />
      <div className="g-desktop">
        <Sidebar label="Library" header={<Wordmark />}>
          <NavItem icon={<Home size={18} />} label="Home" />
          <NavItem icon={<Disc3 size={18} />} label="Albums" active meta="1,284" />
          <NavItem icon={<Mic2 size={18} />} label="Artists" meta="412" />
          <NavItem icon={<ListMusic size={18} />} label="Playlists" />
          <NavSection title="Sources">
            <NavItem icon={<HardDrive size={18} />} label="This computer" />
            <NavItem icon={<Radio size={18} />} label="Home server" />
          </NavSection>
        </Sidebar>
        <main className="g-desktop__main">
          <header className="g-page-head">
            <div>
              <span className="ta-label">Home server</span>
              <h1 className="ta-headline">Albums</h1>
            </div>
            <Button icon={<Search size={16} />}>Search</Button>
          </header>
          <AlbumGrid label="Albums">
            {albums.map((a) => (
              <AlbumCard key={a.title} title={a.title} artist={a.artist} badge={a.badge} />
            ))}
          </AlbumGrid>
        </main>
        <PlayerBar
          className="g-desktop__player"
          track={track}
          {...player}
          signalPath={bitPerfectPath}
          onOpenSignalPath={onOpenSignal}
          outputName="USB DAC"
        />
      </div>
    </div>
  );
}

function MobileFrame() {
  const player = usePlayer();
  const [expanded, setExpanded] = useState(false);
  return (
    <div className="g-frame g-frame--phone">
      <AmbientBackdrop src={track.artUrl} contained />
      <div className="g-phone">
        {expanded ? (
          <div className="g-phone__now">
            <Button variant="ghost" size="sm" onClick={() => setExpanded(false)}>
              Close
            </Button>
            <NowPlaying track={track} {...player} signalPath={modifiedPath} />
          </div>
        ) : (
          <>
            <div className="g-phone__content">
              <span className="ta-label">Album</span>
              <h1 className="ta-headline">Quiet Machinery</h1>
              <p className="ta-secondary">Lena Osk · 2024 · 24-bit / 96 kHz</p>
              <TrackList label="Tracks">
                {tracks.map((t, i) => (
                  <TrackRow key={t.title} index={i + 1} {...t} current={i === 1} />
                ))}
              </TrackList>
            </div>
            <div className="g-phone__dock">
              <MiniPlayer
                track={track}
                playing={player.playing}
                position={player.position}
                onPlayPause={player.onPlayPause}
                onExpand={() => setExpanded(true)}
                signalPath={modifiedPath}
              />
              <TabBar label="Main">
                <TabItem icon={<Home size={20} />} label="Home" />
                <TabItem icon={<Library size={20} />} label="Library" active />
                <TabItem icon={<Search size={20} />} label="Search" />
                <TabItem icon={<Speaker size={20} />} label="Devices" />
              </TabBar>
            </div>
          </>
        )}
      </div>
    </div>
  );
}

function AdminFrame() {
  const [open, setOpen] = useState(false);
  return (
    <div className="g-frame g-frame--admin">
      <AmbientBackdrop src={generatedCover("server")} contained />
      <div className="g-admin">
        <Sidebar label="Server" header={<Wordmark />}>
          <NavItem icon={<Activity size={18} />} label="Overview" active />
          <NavItem icon={<FolderOpen size={18} />} label="Library folders" />
          <NavItem icon={<AudioLines size={18} />} label="Scans" />
          <NavItem icon={<Users size={18} />} label="Users" />
          <NavItem icon={<Speaker size={18} />} label="Devices" />
          <NavItem icon={<Settings size={18} />} label="Settings" />
        </Sidebar>
        <main className="g-admin__main">
          <header className="g-page-head">
            <div>
              <span className="ta-label">Server</span>
              <h1 className="ta-headline">Overview</h1>
            </div>
            <Button variant="primary" icon={<Plus size={16} />} onClick={() => setOpen(true)}>
              Add folder
            </Button>
          </header>
          <div className="g-stats">
            <Glass className="g-stat">
              <span className="ta-label">Tracks</span>
              <span className="g-stat__value">18,402</span>
              <span className="ta-secondary">in 1,284 albums</span>
            </Glass>
            <Glass className="g-stat">
              <span className="ta-label">Last scan</span>
              <span className="g-stat__value">12 min ago</span>
              <span className="ta-secondary">3 added, 0 removed</span>
            </Glass>
            <Glass className="g-stat">
              <span className="ta-label">Now streaming</span>
              <span className="g-stat__value">2</span>
              <span className="ta-secondary">1 original, 1 transcoded</span>
            </Glass>
          </div>
          <Glass className="g-panel">
            <h2 className="ta-title">Library folders</h2>
            <table className="g-table">
              <thead>
                <tr>
                  <th scope="col">Folder</th>
                  <th scope="col">Tracks</th>
                  <th scope="col">Status</th>
                </tr>
              </thead>
              <tbody>
                <tr>
                  <td className="ta-data">/music/lossless</td>
                  <td className="ta-data">16,930</td>
                  <td className="ta-secondary">Watching for changes</td>
                </tr>
                <tr>
                  <td className="ta-data">/music/dsd</td>
                  <td className="ta-data">1,472</td>
                  <td className="ta-secondary">Scheduled scan, every 6 hours</td>
                </tr>
              </tbody>
            </table>
          </Glass>
        </main>
      </div>
      <Dialog
        open={open}
        onClose={() => setOpen(false)}
        title="Add library folder"
        actions={
          <>
            <Button variant="ghost" onClick={() => setOpen(false)}>
              Cancel
            </Button>
            <Button variant="primary" onClick={() => setOpen(false)}>
              Add folder
            </Button>
          </>
        }
      >
        <p className="ta-secondary">
          Choose a folder inside <span className="ta-data">/music</span>. Tonearm reads it but never
          changes your files.
        </p>
      </Dialog>
    </div>
  );
}

function Swatch({ name, value, note }: { name: string; value: string; note?: string }) {
  return (
    <div className="g-swatch">
      <span className="g-swatch__chip" style={{ background: value }} />
      <span className="g-swatch__name">{name}</span>
      <span className="ta-data ta-tertiary">{note ?? value}</span>
    </div>
  );
}

function Gallery() {
  const [signalOpen, setSignalOpen] = useState(false);
  const c = tokens.color;
  return (
    <>
      <a className="ta-skip-link" href="#main">
        Skip to content
      </a>
      <AmbientBackdrop src={track.artUrl} />
      <main id="main" className="g-page">
        <header className="g-hero">
          <Wordmark />
          <h1 className="ta-display g-hero__title">Smoked acrylic, lit by the record.</h1>
          <p className="g-hero__lede ta-secondary">
            One design language for the Tonearm server, desktop app and mobile app. Surfaces are
            tinted glass over a warm near-black plinth. The only light comes from the album that is
            playing. Colour that means something is reserved for the Signal Path.
          </p>
          <div className="g-hero__trace">
            <StatusBadge status="bitPerfect" />
            <StatusBadge status="unknown" />
            <StatusBadge status="modified" />
            <StatusBadge status="problem" />
          </div>
        </header>

        <section className="g-section" aria-labelledby="desktop">
          <h2 id="desktop" className="ta-title">
            Desktop
          </h2>
          <p className="ta-secondary">
            Floating sidebar and player bar in thick glass. The player bar shows the Signal Path
            trace and the output format; selecting it opens the full report.
          </p>
          <DesktopFrame onOpenSignal={() => setSignalOpen(true)} />
        </section>

        <div className="g-split">
          <section className="g-section" aria-labelledby="mobile">
            <h2 id="mobile" className="ta-title">
              Mobile
            </h2>
            <p className="ta-secondary">
              Touch-first: 44 px minimum targets, mini player docked above the tab bar. Tap the mini
              player to open Now Playing.
            </p>
            <MobileFrame />
          </section>
          <section className="g-section" aria-labelledby="signal">
            <h2 id="signal" className="ta-title">
              Signal Path
            </h2>
            <p className="ta-secondary">
              Every stage shows what was configured next to what the device reports. When a value
              can't be read back, the stage says so instead of guessing.
            </p>
            <Glass level="regular" className="g-panel">
              <SignalPathPanel path={modifiedPath} />
            </Glass>
          </section>
        </div>

        <section className="g-section" aria-labelledby="server">
          <h2 id="server" className="ta-title">
            Server admin
          </h2>
          <p className="ta-secondary">
            The same glass and type in a denser layout. Without a track playing, the server uses a
            generated cover for its light.
          </p>
          <AdminFrame />
        </section>

        <section className="g-section" aria-labelledby="tokens">
          <h2 id="tokens" className="ta-title">
            Tokens
          </h2>
          <div className="g-swatches">
            <Swatch name="Plinth" value={c.base.plinth} />
            <Swatch name="Text" value={c.text.primary} />
            <Swatch name="Text, secondary" value={c.text.secondary} />
            <Swatch name="Text, tertiary" value={c.text.tertiary} />
            <Swatch name="Accent" value={c.accent.default} />
            <Swatch name="Bit-perfect" value={c.status.bitPerfect} />
            <Swatch name="Unknown" value={c.status.unknown} />
            <Swatch name="Modified" value={c.status.modified} />
            <Swatch name="Problem" value={c.status.problem} />
          </div>
          <div className="g-glass-levels">
            {(["thin", "regular", "thick"] as const).map((l) => (
              <Glass key={l} level={l} interactive className="g-glass-sample">
                <span className="ta-label">Glass, {l}</span>
                <span className="ta-data ta-secondary">
                  blur {tokens.glass.blur[l]} · solid {glassSolid[l]}
                </span>
              </Glass>
            ))}
          </div>
          <div className="g-type">
            <p className="ta-display">Display — Bricolage Grotesque</p>
            <p className="ta-title">Title — the playing track, page names</p>
            <p>Body — Hanken Grotesk, for everything people read.</p>
            <p className="ta-data">Data — Martian Mono · 24-bit / 96 kHz · −0.3 dB</p>
            <p className="ta-label">Label — group headings</p>
          </div>
          <EmptyState
            icon={<FolderOpen size={22} />}
            title="No library folders yet"
            body="Add a folder inside /music to start scanning. Your files are read, never changed."
            action={<Button variant="primary">Add folder</Button>}
          />
        </section>
      </main>
      <Dialog
        open={signalOpen}
        onClose={() => setSignalOpen(false)}
        title="Signal path"
        variant="sheet"
      >
        <SignalPathPanel path={bitPerfectPath} hideLabel />
      </Dialog>
    </>
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

createRoot(root).render(
  <StrictMode>
    <Gallery />
  </StrictMode>,
);
