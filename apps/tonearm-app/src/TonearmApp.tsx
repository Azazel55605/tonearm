/** The app inside Tauri: a real server library played by the Rust engine. */
import { useEffect, useState, useSyncExternalStore } from "react";
import { Activity, Disc3, FolderTree, Home, Library, LogOut, Search, Speaker } from "lucide-react";
import {
  AmbientBackdrop,
  AppShell,
  Dialog,
  EmptyState,
  Glass,
  MiniPlayer,
  MobileNowPlaying,
  NavItem,
  NavSection,
  NowPlayingView,
  PlayerBar,
  SignalPathPanel,
  Sidebar,
  TabBar,
  TabItem,
  TrackList,
  TrackRow,
  useArtPalette,
  useDocumentArtPalette,
  withViewTransition,
  type NowPlayingTab,
  type NowPlayingTrack,
  type TrackDetailsData,
} from "@tonearm/design";
import {
  artUrl,
  errorText,
  formatBadge,
  outputs,
  server,
  type Album,
  type ServerInfo,
  type Track,
} from "./bridge";
import { Diagnostics } from "./Diagnostics";
import {
  AlbumScreen,
  AlbumsScreen,
  Connect,
  DevicesScreen,
  FoldersScreen,
  SearchScreen,
} from "./screens";
import { usePlayer, type Player } from "./usePlayer";

type Screen =
  | { kind: "albums" }
  | { kind: "album"; id: number }
  | { kind: "folders" }
  | { kind: "search" }
  | { kind: "nowPlaying" }
  | { kind: "devices" }
  | { kind: "diagnostics" };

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

const nothingPlaying: NowPlayingTrack = {
  title: "Nothing playing",
  artist: "Choose an album or track",
  album: "",
  durationSec: 0,
};

function nowPlaying(t: Track | null): NowPlayingTrack {
  if (!t) return nothingPlaying;
  return {
    title: t.title,
    artist: t.artist.name,
    album: t.album.name,
    artUrl: artUrl(t.artworkId, 768),
    durationSec: t.durationMs / 1000,
  };
}

function details(t: Track | null): TrackDetailsData {
  return {
    title: t?.title ?? "",
    artist: t?.artist.name ?? "",
    album: t?.album.name ?? "",
    albumArtist: t?.albumArtist.name,
    year: t?.year ?? undefined,
    trackNumber: t?.trackNumber ?? undefined,
    discNumber: t?.discNumber ?? undefined,
    genre: t?.genre ?? undefined,
    credits: [],
    file: {
      path: t?.fileName ?? "",
      codec: t?.format.codec.toUpperCase() ?? "",
      container: t?.fileName.split(".").pop()?.toUpperCase() ?? "",
      sizeBytes: t?.fileSize ?? 0,
      bitrateKbps: t?.format.bitrateKbps ?? 0,
      sampleRate: t?.format.sampleRate ?? 0,
      bitDepth: t?.format.bitDepth ?? 0,
      channels: t?.format.channels ?? 0,
    },
  };
}

/** The queue as a plain list: playing a row jumps there. */
function QueueList({ p }: { p: Player }) {
  if (p.queue.length === 0) {
    return <EmptyState title="The queue is empty" body="Play an album or a track to fill it." />;
  }
  return (
    <TrackList label="Queue">
      {p.queue.map((t, i) => (
        <TrackRow
          key={`${t.id}-${i}`}
          index={i + 1}
          title={t.title}
          artist={t.artist.name}
          durationSec={t.durationMs / 1000}
          format={formatBadge(t.format)}
          current={i === p.index}
          onPlay={() => p.playTracks(p.queue, i)}
        />
      ))}
    </TrackList>
  );
}

function Connected({ info, onDisconnect }: { info: ServerInfo; onDisconnect: () => void }) {
  const p = usePlayer();
  const track = nowPlaying(p.current);
  const palette = useArtPalette(track.artUrl);
  useDocumentArtPalette(palette);
  const narrow = useNarrow();
  const [screen, setScreen] = useState<Screen>({ kind: "albums" });
  const [tab, setTab] = useState<NowPlayingTab>("queue");
  const [signalOpen, setSignalOpen] = useState(false);
  const [mobilePlayer, setMobilePlayer] = useState(false);
  const [outputName, setOutputName] = useState("…");

  // Re-read on every screen change: the Output device screen may have changed it.
  useEffect(() => {
    let live = true;
    outputs.list().then(
      (l) => {
        if (live) setOutputName(l.devices.find((d) => d.id === l.selected)?.name ?? l.selected);
      },
      () => {
        if (live) setOutputName("Unknown output");
      },
    );
    return () => {
      live = false;
    };
  }, [screen.kind]);

  const go = (s: Screen) => withViewTransition(() => setScreen(s));
  const openAlbum = (a: Album) => go({ kind: "album", id: a.id });
  const currentId = p.current?.id ?? null;
  const positionSec = p.positionMs / 1000;

  const content =
    screen.kind === "album" ? (
      <AlbumScreen id={screen.id} currentId={currentId} onPlay={p.playTracks} />
    ) : screen.kind === "folders" ? (
      <FoldersScreen currentId={currentId} onPlay={p.playTracks} />
    ) : screen.kind === "search" ? (
      <SearchScreen currentId={currentId} onPlay={p.playTracks} onOpenAlbum={openAlbum} />
    ) : screen.kind === "devices" ? (
      <DevicesScreen />
    ) : screen.kind === "diagnostics" ? (
      <Diagnostics />
    ) : (
      <AlbumsScreen onOpen={openAlbum} />
    );

  const errorBanner = p.error && (
    <p className="app-error" role="alert">
      {p.error}
    </p>
  );

  if (narrow) {
    return (
      <>
        <AmbientBackdrop src={track.artUrl} />
        {mobilePlayer ? (
          <div className="app-mobile-player">
            <MobileNowPlaying
              track={track}
              palette={palette}
              playing={p.playing}
              position={positionSec}
              signalPath={p.signalPath}
              lyrics={null}
              details={details(p.current)}
              queue={<QueueList p={p} />}
              onSeek={p.seek}
              onPlayPause={p.playPause}
              onPrevious={p.previous}
              onNext={p.next}
              onClose={() => withViewTransition(() => setMobilePlayer(false))}
              artTransitionName="now-art"
            />
          </div>
        ) : (
          <div className="app-mobile">
            <Glass level="thin" flat as="section" className="app-mobile__content">
              {content}
            </Glass>
            <div className="app-mobile__dock">
              {errorBanner}
              <MiniPlayer
                track={track}
                playing={p.playing}
                position={positionSec}
                onPlayPause={p.playPause}
                onExpand={() => withViewTransition(() => setMobilePlayer(true))}
                signalPath={p.signalPath}
                artTransitionName="now-art"
              />
              <TabBar label="Main">
                <TabItem
                  icon={<Library size={20} />}
                  label="Albums"
                  active={screen.kind === "albums" || screen.kind === "album"}
                  onSelect={() => setScreen({ kind: "albums" })}
                />
                <TabItem
                  icon={<FolderTree size={20} />}
                  label="Folders"
                  active={screen.kind === "folders"}
                  onSelect={() => setScreen({ kind: "folders" })}
                />
                <TabItem
                  icon={<Search size={20} />}
                  label="Search"
                  active={screen.kind === "search"}
                  onSelect={() => setScreen({ kind: "search" })}
                />
                <TabItem
                  icon={<Speaker size={20} />}
                  label="Output"
                  active={screen.kind === "devices"}
                  onSelect={() => setScreen({ kind: "devices" })}
                />
              </TabBar>
            </div>
          </div>
        )}
      </>
    );
  }

  return (
    <>
      <AmbientBackdrop src={track.artUrl} />
      <AppShell
        sidebar={
          <Sidebar
            label="Library"
            header={<span className="app-wordmark">Tonearm</span>}
            footer={
              <div className="app-account">
                <span className="ta-secondary">
                  {info.username} · {info.url.replace(/^https?:\/\//, "")}
                </span>
                <NavItem icon={<LogOut size={18} />} label="Disconnect" onSelect={onDisconnect} />
              </div>
            }
          >
            <NavItem
              icon={<Home size={18} />}
              label="Albums"
              active={screen.kind === "albums" || screen.kind === "album"}
              onSelect={() => go({ kind: "albums" })}
            />
            <NavItem
              icon={<FolderTree size={18} />}
              label="Folders"
              active={screen.kind === "folders"}
              onSelect={() => go({ kind: "folders" })}
            />
            <NavItem
              icon={<Search size={18} />}
              label="Search"
              active={screen.kind === "search"}
              onSelect={() => go({ kind: "search" })}
            />
            <NavItem
              icon={<Disc3 size={18} />}
              label="Now playing"
              active={screen.kind === "nowPlaying"}
              onSelect={() => go({ kind: "nowPlaying" })}
            />
            <NavSection title="Playback">
              <NavItem
                icon={<Speaker size={18} />}
                label="Output device"
                active={screen.kind === "devices"}
                onSelect={() => go({ kind: "devices" })}
              />
              <NavItem
                icon={<Activity size={18} />}
                label="Diagnostics"
                active={screen.kind === "diagnostics"}
                onSelect={() => go({ kind: "diagnostics" })}
              />
            </NavSection>
          </Sidebar>
        }
        player={
          <PlayerBar
            track={track}
            playing={p.playing}
            onPlayPause={p.playPause}
            onPrevious={p.previous}
            onNext={p.next}
            position={positionSec}
            onSeek={p.seek}
            signalPath={p.signalPath}
            onOpenSignalPath={() => setSignalOpen(true)}
            outputName={outputName}
            onOpenNowPlaying={() =>
              go(screen.kind === "nowPlaying" ? { kind: "albums" } : { kind: "nowPlaying" })
            }
            artTransitionName={screen.kind === "nowPlaying" ? undefined : "now-art"}
          />
        }
      >
        {screen.kind === "nowPlaying" ? (
          <NowPlayingView
            track={track}
            palette={palette}
            playing={p.playing}
            position={positionSec}
            signalPath={p.signalPath}
            lyrics={null}
            details={details(p.current)}
            queue={<QueueList p={p} />}
            onSeek={p.seek}
            onClose={() => go({ kind: "albums" })}
            tab={tab}
            onTabChange={setTab}
            artTransitionName="now-art"
          />
        ) : (
          <Glass level="thin" flat as="section" className="app-pane">
            {errorBanner}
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

export function TonearmApp() {
  const [info, setInfo] = useState<ServerInfo | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    server.status().then(setInfo, (e: unknown) => setError(errorText(e)));
  }, []);

  if (error) {
    return (
      <p className="app-error" role="alert">
        {error}
      </p>
    );
  }
  if (info === undefined) return null;
  if (info === null) return <Connect onConnected={setInfo} />;
  return (
    <Connected
      info={info}
      onDisconnect={() => {
        void server.disconnect().finally(() => setInfo(null));
      }}
    />
  );
}
