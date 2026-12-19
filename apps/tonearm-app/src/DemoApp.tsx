import { useMemo, useState, useSyncExternalStore } from "react";
import {
  Activity,
  Disc3,
  HardDrive,
  Home,
  Library,
  Radio,
  Search,
  Settings as SettingsIcon,
  Speaker,
  Palette,
} from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  AmbientBackdrop,
  AppShell,
  Dialog,
  EmptyState,
  Glass,
  MaterialSettings,
  MiniPlayer,
  MobileNowPlaying,
  NavItem,
  NavSection,
  NowPlayingView,
  PlayerBar,
  QueueView,
  SignalPathPanel,
  Sidebar,
  TabBar,
  TabItem,
  useArtPalette,
  useDocumentArtPalette,
  withViewTransition,
  type NowPlayingTab,
  generatedCover,
} from "@tonearm/design";
import { coverFor, demoAlbums, firstTrackOf, useDemoPlayer } from "@tonearm/design/demo";
import { Diagnostics } from "./Diagnostics";
import { Settings } from "./Settings";

type Screen = "albums" | "nowPlaying" | "search" | "devices" | "diagnostics" | "settings";

const narrowQuery = "(max-width: 760px)";
function useNarrow() {
  return useSyncExternalStore(
    (cb) => {
      const mq = matchMedia(narrowQuery);
      mq.addEventListener("change", cb);
      return () => mq.removeEventListener("change", cb);
    },
    () => matchMedia(narrowQuery).matches,
  );
}

function Albums({ onPlay }: { onPlay: (albumTitle: string) => void }) {
  return (
    <>
      <header className="app-head">
        <span className="ta-label">Sample library</span>
        <h1 className="ta-headline">Albums</h1>
      </header>
      <AlbumGrid label="Albums">
        {demoAlbums.map((a) => (
          <AlbumCard
            key={a.title}
            title={a.title}
            artist={a.artist}
            badge={a.badge}
            artUrl={coverFor(a)}
            onOpen={() => onPlay(a.title)}
          />
        ))}
      </AlbumGrid>
    </>
  );
}

function NotYet({ title }: { title: string }) {
  return (
    <EmptyState
      icon={<Search size={22} />}
      title={`${title} isn't built yet`}
      body="This skeleton plays a simulated sample library so the interface can be tested. Real playback arrives with the audio engine."
    />
  );
}

export function DemoApp() {
  const p = useDemoPlayer(1);
  const fallbackArt = useMemo(
    () => generatedCover(`${p.track.artist} — ${p.track.album}`),
    [p.track.artist, p.track.album],
  );
  const palette = useArtPalette(p.track.artUrl, undefined, fallbackArt);
  useDocumentArtPalette(palette);
  const narrow = useNarrow();
  const [screen, setScreen] = useState<Screen>("albums");
  const [tab, setTab] = useState<NowPlayingTab>("lyrics");
  const [mobilePlayer, setMobilePlayer] = useState(false);
  const [signalOpen, setSignalOpen] = useState(false);
  const [settingsCategory, setSettingsCategory] = useState<string>();

  const play = (album: string) => p.playIndex(firstTrackOf(album));
  const queue = <QueueView queue={p.queue} {...p.queueHandlers} />;
  const go = (s: Screen) => withViewTransition(() => setScreen(s));

  const content =
    screen === "settings" ? (
      <Settings
        narrow={narrow}
        category={settingsCategory}
        onCategory={setSettingsCategory}
        onBack={() => setSettingsCategory(undefined)}
        categories={[
          {
            id: "appearance",
            label: "Appearance",
            summary: "Theme, glass, grain and the cover glow",
            icon: <Palette size={18} />,
            content: <MaterialSettings artUrl={p.track.artUrl} />,
          },
        ]}
      />
    ) : screen === "diagnostics" ? (
      <Diagnostics />
    ) : screen === "search" ? (
      <NotYet title="Search" />
    ) : screen === "devices" ? (
      <NotYet title="Device selection" />
    ) : (
      <Albums onPlay={play} />
    );

  if (narrow) {
    return (
      <>
        <AmbientBackdrop src={p.track.artUrl} />
        <div className="app-mobile-player">
          <MobileNowPlaying
            open={mobilePlayer}
            track={p.track}
            previousTrack={p.previousTrack}
            nextTrack={p.nextTrack}
            onSwipePrevious={p.onSwipePrevious}
            palette={palette}
            playing={p.playing}
            position={p.position}
            signalPath={p.signalPath}
            lyrics={p.lyrics}
            details={p.details}
            queue={queue}
            onSeek={p.onSeek}
            onPlayPause={p.onPlayPause}
            onPrevious={p.onPrevious}
            onNext={p.onNext}
            onClose={() => setMobilePlayer(false)}
            artTransitionName="now-art"
          />
        </div>
        <div className="app-mobile" inert={mobilePlayer} aria-hidden={mobilePlayer}>
          <main className="app-mobile__content">{content}</main>
          <div className="app-mobile__dock">
            <MiniPlayer
              track={p.track}
              playing={p.playing}
              position={p.position}
              onPlayPause={p.onPlayPause}
              onExpand={() => setMobilePlayer(true)}
              signalPath={p.signalPath}
              artTransitionName="now-art"
            />
            <TabBar label="Main">
              <TabItem
                icon={<Library size={20} />}
                label="Library"
                active={screen === "albums" || screen === "nowPlaying"}
                onSelect={() => setScreen("albums")}
              />
              <TabItem
                icon={<Search size={20} />}
                label="Search"
                active={screen === "search"}
                onSelect={() => setScreen("search")}
              />
              <TabItem
                icon={<Speaker size={20} />}
                label="Devices"
                active={screen === "devices"}
                onSelect={() => setScreen("devices")}
              />
              <TabItem
                icon={<Activity size={20} />}
                label="Diagnostics"
                active={screen === "diagnostics"}
                onSelect={() => setScreen("diagnostics")}
              />
              <TabItem
                icon={<SettingsIcon size={20} />}
                label="Settings"
                active={screen === "settings"}
                onSelect={() => setScreen("settings")}
              />
            </TabBar>
          </div>
        </div>
      </>
    );
  }

  return (
    <>
      <AmbientBackdrop src={p.track.artUrl} />
      <AppShell
        flush
        sidebar={
          <Sidebar label="Library" header={<span className="app-wordmark">Tonearm</span>}>
            <NavItem
              icon={<Home size={18} />}
              label="Albums"
              active={screen === "albums"}
              onSelect={() => go("albums")}
            />
            <NavItem
              icon={<Disc3 size={18} />}
              label="Now playing"
              active={screen === "nowPlaying"}
              onSelect={() => go("nowPlaying")}
            />
            <NavItem
              icon={<Search size={18} />}
              label="Search"
              active={screen === "search"}
              onSelect={() => go("search")}
            />
            <NavSection title="Sources">
              <NavItem icon={<HardDrive size={18} />} label="This computer" />
              <NavItem icon={<Radio size={18} />} label="Home server" />
            </NavSection>
            <NavSection title="App">
              <NavItem
                icon={<Activity size={18} />}
                label="Diagnostics"
                active={screen === "diagnostics"}
                onSelect={() => go("diagnostics")}
              />
              <NavItem
                icon={<SettingsIcon size={18} />}
                label="Settings"
                active={screen === "settings"}
                onSelect={() => go("settings")}
              />
            </NavSection>
          </Sidebar>
        }
        player={
          <PlayerBar
            track={p.track}
            playing={p.playing}
            onPlayPause={p.onPlayPause}
            onPrevious={p.onPrevious}
            onNext={p.onNext}
            position={p.position}
            onSeek={p.onSeek}
            volume={p.volume}
            onVolume={p.onVolume}
            signalPath={p.signalPath}
            onOpenSignalPath={() => setSignalOpen(true)}
            outputName="Simulated output"
            onOpenNowPlaying={() => go(screen === "nowPlaying" ? "albums" : "nowPlaying")}
            artTransitionName={screen === "nowPlaying" ? undefined : "now-art"}
          />
        }
      >
        {screen === "nowPlaying" ? (
          <NowPlayingView
            track={p.track}
            palette={palette}
            playing={p.playing}
            position={p.position}
            signalPath={p.signalPath}
            lyrics={p.lyrics}
            details={p.details}
            queue={queue}
            onSeek={p.onSeek}
            onClose={() => go("albums")}
            tab={tab}
            onTabChange={setTab}
            artTransitionName="now-art"
          />
        ) : (
          <Glass level="thin" flat as="section" className="app-pane">
            {content}
          </Glass>
        )}
      </AppShell>
      <Dialog
        open={signalOpen}
        onClose={() => setSignalOpen(false)}
        title="Signal path"
        variant="sheet"
      >
        <SignalPathPanel path={p.signalPath} hideLabel />
      </Dialog>
    </>
  );
}
