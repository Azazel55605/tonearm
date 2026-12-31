import { StrictMode, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  Activity,
  AudioLines,
  ChartNoAxesColumn,
  Heart,
  History as HistoryIcon,
  Disc3,
  FolderOpen,
  HardDrive,
  Home,
  Inbox,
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
  MobileNowPlaying,
  NavItem,
  NavSection,
  NowPlayingView,
  NowStreaming,
  PlayerBar,
  VolumeButton,
  VolumePanel,
  PlayerFlyout,
  QueueView,
  SignalPathPanel,
  Sidebar,
  StatusBadge,
  TabBar,
  TabItem,
  TrackList,
  TrackRow,
  artStyle,
  generatedCover,
  glassSolid,
  tokens,
  useArtPalette,
  withViewTransition,
  type NowPlayingTab,
  simulatedVisualizer,
  initializeMaterials,
  updateMaterials,
  useMaterials,
  useReactiveGlow,
  SelectField,
  type GlowLevel,
  CrossfadeSetting,
  DEFAULT_NORMALIZATION,
  NormalizationSetting,
  RadioControls,
  Segmented,
  type RadioState,
  type Normalization,
  EqEditor,
  SoundCard,
  exportApo,
  flatGraphic,
  parseApo,
  skippedNotice,
  type Crossfade,
  type EqPreset,
  type OutputSound,
  FavouriteButton,
  RankedList,
  ScrollRow,
  ShortcutRow,
  ShortcutTile,
  Chip,
  ChipRow,
  type LoopControl,
  type LoopMarkers,
  SmartRuleEditor,
  emptyRules,
  type SmartRules,
  SleepTimer,
  type SleepTimerState,
} from "../src";
import { coverFor, demoAlbums, demoModifiedPath, demoSessions, useDemoPlayer } from "../src/demo";

/** A and B markers with local state; the app's engine repeats the passage. */
function useLoopDemo(position: number): LoopControl {
  const [markers, setMarkers] = useState<LoopMarkers | null>({ a: 42, b: 71 });
  return {
    markers,
    onSetA: () => setMarkers({ a: position, b: null }),
    onSetB: () => setMarkers((m) => m && { ...m, b: position }),
    onClear: () => setMarkers(null),
  };
}

/** The sleep timer with local state; the app's timer runs in native code. */
function SleepDemo({ sheet = false }: { sheet?: boolean }) {
  const [state, setState] = useState<SleepTimerState>({ mode: "off", endsAt: null });
  return (
    <SleepTimer
      state={state}
      sheet={sheet}
      onChoose={(c) =>
        setState(
          c.mode === "minutes"
            ? { mode: "minutes", endsAt: Date.now() + c.minutes * 60_000 }
            : { mode: c.mode, endsAt: null },
        )
      }
    />
  );
}

/** The You tab's parts with local state. */
function YouDemo() {
  const [fav, setFav] = useState(true);
  const [name, setName] = useState("Late-night jazz");
  const [tags, setTags] = useState(["Late night", "Vinyl rips"]);
  const [rules, setRules] = useState<SmartRules>(() => ({
    ...emptyRules(),
    rules: [
      { field: "genre", op: "contains", value: "jazz" },
      { field: "lastPlayed", op: "notInTheLast", value: { amount: 3, unit: "months" } },
    ],
  }));
  return (
    <div className="g-you">
      <ShortcutRow label="Your music">
        <ShortcutTile
          icon={<Heart size={20} />}
          title="Favourites"
          meta="128 tracks"
          onOpen={() => {}}
        />
        <ShortcutTile
          icon={<HistoryIcon size={20} />}
          title="History"
          meta="2 h ago"
          onOpen={() => {}}
        />
        <ShortcutTile
          icon={<ChartNoAxesColumn size={20} />}
          title="Stats"
          meta="6 h 12 min this week"
          onOpen={() => {}}
        />
        <ShortcutTile
          icon={<Inbox size={20} />}
          title="New music"
          badge="12 new"
          onOpen={() => {}}
        />
      </ShortcutRow>
      <ScrollRow label="Mixes">
        {["On repeat", "Rediscover", "Recently added", "Never played", "Late-night jazz"].map(
          (t, i) => (
            <AlbumCard
              key={t}
              title={t}
              artist={`${20 + i * 7} tracks`}
              badge={i === 4 ? "Smart" : "Mix"}
              onOpen={() => {}}
            />
          ),
        )}
      </ScrollRow>
      <ChipRow label="Tags">
        {tags.map((t) => (
          <Chip
            key={t}
            removeLabel={`Remove tag ${t}`}
            onRemove={() => setTags(tags.filter((x) => x !== t))}
          >
            {t}
          </Chip>
        ))}
        <Chip
          dashed
          icon={<Plus size={14} />}
          onSelect={() => setTags(["Late night", "Vinyl rips"])}
        >
          Add tag
        </Chip>
      </ChipRow>
      <TrackList label="Favourite tracks">
        <TrackRow
          title="Blue in green"
          artist="Miles Davis"
          durationSec={337}
          favourite={{ on: fav, onToggle: () => setFav(!fav) }}
        />
        <TrackRow
          title="So what"
          artist="Miles Davis"
          durationSec={562}
          favourite={{ on: false, onToggle: () => {} }}
        />
      </TrackList>
      <RankedList
        label="Top artists"
        items={[
          { key: "1", title: "Miles Davis", count: "42 plays" },
          { key: "2", title: "Bill Evans", count: "31 plays" },
          { key: "3", title: "Nina Simone", count: "18 plays" },
        ]}
      />
      <Glass className="g-you__editor">
        <SmartRuleEditor
          name={name}
          onName={setName}
          rules={rules}
          onRules={setRules}
          codecs={["flac", "alac", "mp3"]}
          sampleRates={[44_100, 48_000, 96_000, 192_000]}
          tags={[{ id: "0".repeat(32), name: "Late night" }]}
          count={{ trackCount: 214, durationMs: 54_120_000 }}
        />
      </Glass>
      <FavouriteButton on={false} onToggle={() => {}} disabled hint="Needs the server" />
    </div>
  );
}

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

function DesktopFrame() {
  const materials = useMaterials();
  const p = useDemoPlayer(1);
  const palette = useArtPalette(p.track.artUrl);
  const [view, setView] = useState<"library" | "nowPlaying">("library");
  const [tab, setTab] = useState<NowPlayingTab>("lyrics");
  const [signalOpen, setSignalOpen] = useState(false);
  const loop = useLoopDemo(p.position);
  return (
    <div className="g-frame g-frame--desktop ta-art" style={artStyle(palette)}>
      <AmbientBackdrop src={p.track.artUrl} contained />
      <div className="g-desktop">
        <Sidebar label="Library" header={<Wordmark />}>
          <NavItem icon={<Home size={18} />} label="Home" />
          <NavItem
            icon={<Disc3 size={18} />}
            label="Albums"
            active={view === "library"}
            meta="1,284"
            onSelect={() => setView("library")}
          />
          <NavItem icon={<Mic2 size={18} />} label="Artists" meta="412" />
          <NavItem icon={<ListMusic size={18} />} label="Playlists" />
          <NavSection title="Sources">
            <NavItem icon={<HardDrive size={18} />} label="This computer" />
            <NavItem icon={<Radio size={18} />} label="Home server" />
          </NavSection>
        </Sidebar>
        {view === "nowPlaying" ? (
          <NowPlayingView
            sleepTimer={<SleepDemo />}
            loop={loop}
            track={p.track}
            palette={palette}
            playing={p.playing}
            position={p.position}
            signalPath={p.signalPath}
            lyrics={p.lyrics}
            details={p.details}
            queue={<QueueView queue={p.queue} {...p.queueHandlers} />}
            onSeek={p.onSeek}
            onClose={() => withViewTransition(() => setView("library"))}
            tab={tab}
            onTabChange={setTab}
            artTransitionName="g-desktop-art"
            visualizer={simulatedVisualizer}
          />
        ) : (
          <Glass level="thin" flat className="g-desktop__main">
            <header className="g-page-head">
              <div>
                <span className="ta-label">Home server</span>
                <h1 className="ta-headline">Albums</h1>
              </div>
              <Button icon={<Search size={16} />}>Search</Button>
            </header>
            <AlbumGrid label="Albums">
              {demoAlbums.map((a) => (
                <AlbumCard
                  key={a.title}
                  title={a.title}
                  artist={a.artist}
                  badge={a.badge}
                  artUrl={coverFor(a)}
                />
              ))}
            </AlbumGrid>
          </Glass>
        )}
        <PlayerBar
          className="g-desktop__player"
          glow={materials.glow !== "off" && materials.barGlow}
          visualizer={simulatedVisualizer}
          track={p.track}
          playing={p.playing}
          onPlayPause={p.onPlayPause}
          onPrevious={p.onPrevious}
          onNext={p.onNext}
          position={p.position}
          loop={loop.markers}
          onSeek={p.onSeek}
          volume={p.volume}
          onVolume={p.onVolume}
          muted={p.muted}
          onMuted={p.onMuted}
          signalPath={p.signalPath}
          onOpenSignalPath={() => setSignalOpen(true)}
          outputName="USB DAC"
          onOpenNowPlaying={() =>
            withViewTransition(() =>
              setView((v) => (v === "nowPlaying" ? "library" : "nowPlaying")),
            )
          }
          artTransitionName={view === "nowPlaying" ? undefined : "g-desktop-art"}
        />
      </div>
      <Dialog
        open={signalOpen}
        onClose={() => setSignalOpen(false)}
        title="Signal path"
        variant="sheet"
      >
        <SignalPathPanel path={p.signalPath} hideLabel />
      </Dialog>
    </div>
  );
}

const exampleCorrection: EqPreset = {
  id: "user:example",
  name: "Headphone correction",
  preampDb: -6.1,
  autoHeadroom: false,
  graphic: false,
  bands: [
    { kind: "lowShelf", freqHz: 105, gainDb: 6.5, q: 0.7 },
    { kind: "peak", freqHz: 180, gainDb: -2.4, q: 1.1 },
    { kind: "peak", freqHz: 1350, gainDb: 1.8, q: 1.9 },
    { kind: "peak", freqHz: 3200, gainDb: -2.6, q: 3 },
    { kind: "peak", freqHz: 5600, gainDb: 3.1, q: 2.4 },
    { kind: "highShelf", freqHz: 10000, gainDb: -1.5, q: 0.7 },
  ],
};

/** EQ, crossfeed and crossfade with local state; nothing reaches an engine here. */
function SoundDemo() {
  const [presets, setPresets] = useState<EqPreset[]>(() => [
    exampleCorrection,
    { ...flatGraphic("My EQ"), id: "user:mine" },
  ]);
  const [output, setOutput] = useState<OutputSound>({
    preset: "user:example",
    bypass: false,
    crossfeed: "medium",
  });
  const [crossfade, setCrossfade] = useState<Crossfade>({ enabled: true, seconds: 6, smart: true });
  const [normalization, setNormalization] = useState<Normalization>({
    ...DEFAULT_NORMALIZATION,
    mode: "auto",
  });
  const [message, setMessage] = useState<string | null>(null);
  const preset = presets.find((p) => p.id === output.preset) ?? presets[0] ?? exampleCorrection;
  const save = (p: EqPreset) => {
    setPresets((all) =>
      all.some((q) => q.id === p.id) ? all.map((q) => (q.id === p.id ? p : q)) : [...all, p],
    );
    setOutput((o) => ({ ...o, preset: p.id }));
  };
  const editor = (compact: boolean) => (
    <EqEditor
      preset={preset}
      builtin={false}
      compact={compact}
      bypass={output.bypass}
      onBypass={(bypass) => setOutput({ ...output, bypass })}
      onChange={save}
      onSaveAs={save}
      onImport={(file) =>
        void file.text().then((text) => {
          try {
            const { preset: imported, skipped } = parseApo(text, file.name.replace(/\.txt$/i, ""));
            save(imported);
            setMessage(skippedNotice(skipped));
          } catch (e) {
            setMessage(e instanceof Error ? e.message : String(e));
          }
        })
      }
      onExport={() => setMessage(exportApo(preset))}
    />
  );
  return (
    <div className="g-sound">
      <div className="g-sound__side">
        <SoundCard
          outputName="USB DAC"
          builtins={[]}
          presets={presets}
          value={output}
          onChange={setOutput}
          onEdit={() => {}}
          modified={output.crossfeed !== "off" || !output.bypass}
        />
        <Glass as="section" className="g-sound__playback">
          <h2 className="ta-title">Playback</h2>
          <CrossfadeSetting value={crossfade} onChange={setCrossfade} />
          <NormalizationSetting
            value={normalization}
            onChange={setNormalization}
            onPreview={setNormalization}
          />
          <RadioDemo />
        </Glass>
        {message && <pre className="ta-data g-sound__message">{message}</pre>}
      </div>
      <Glass className="g-sound__editor">{editor(false)}</Glass>
      <div className="g-frame g-frame--phone g-sound__phone">{editor(true)}</div>
    </div>
  );
}

/** Radio below a queue: off, then on, with its states one click apart. */
const RADIO_STATES = {
  Playing: {},
  Finding: { pending: true },
  Exhausted: { exhausted: true },
  Problem: { error: "The server didn't answer" },
} satisfies Record<string, Partial<RadioState>>;
type RadioDemoState = keyof typeof RADIO_STATES;

function RadioDemo() {
  const [discovery, setDiscovery] = useState<number | null>(null);
  const [shown, setShown] = useState<RadioDemoState>("Playing");
  const radio: RadioState | null =
    discovery === null
      ? null
      : {
          discovery,
          continuing: true,
          pending: false,
          exhausted: false,
          error: null,
          ...RADIO_STATES[shown],
        };
  return (
    <>
      <RadioControls
        radio={radio}
        onStart={() => setDiscovery(50)}
        onContinue={(d) => {
          setDiscovery(d);
          setShown("Playing");
        }}
        onStop={() => setDiscovery(null)}
      />
      {radio && (
        <Segmented
          label="Radio state"
          value={shown}
          options={Object.keys(RADIO_STATES).map((k) => ({
            value: k as RadioDemoState,
            label: k,
          }))}
          onChange={setShown}
        />
      )}
    </>
  );
}

function MobileFrame() {
  const p = useDemoPlayer(0);
  const palette = useArtPalette(p.track.artUrl);
  const [expanded, setExpanded] = useState(false);
  const album = demoAlbums[0];
  // Phones show the receiver's volume while casting, here to a speaker called Kitchen.
  const [volumeOpen, setVolumeOpen] = useState(false);
  const volumeSheet = (
    <Dialog
      open={volumeOpen}
      onClose={() => setVolumeOpen(false)}
      title="Kitchen"
      variant="sheet"
      swipeToClose
    >
      {volumeOpen && (
        <VolumePanel
          label="Group volume"
          level={p.volume}
          onLevel={p.onVolume}
          muted={p.muted}
          onMuted={p.onMuted}
          onStep={(d) => p.onVolume(Math.min(100, Math.max(0, p.volume + d)))}
        />
      )}
    </Dialog>
  );
  const volumeButton = (
    <>
      <VolumeButton
        level={p.volume}
        muted={p.muted}
        name="Kitchen"
        onOpen={() => setVolumeOpen(true)}
      />
      {volumeSheet}
    </>
  );
  const compactVolumeButton = (
    <>
      <VolumeButton
        compact
        level={p.volume}
        muted={p.muted}
        name="Kitchen"
        onOpen={() => setVolumeOpen(true)}
      />
      {volumeSheet}
    </>
  );
  return (
    <div className="g-frame g-frame--phone ta-art" style={artStyle(palette)}>
      <AmbientBackdrop src={p.track.artUrl} contained />
      {expanded ? (
        <MobileNowPlaying
          sleepTimer={<SleepDemo sheet />}
          volume={volumeButton}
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
          queue={<QueueView queue={p.queue} {...p.queueHandlers} />}
          onSeek={p.onSeek}
          onPlayPause={p.onPlayPause}
          onPrevious={p.onPrevious}
          onNext={p.onNext}
          onClose={() => withViewTransition(() => setExpanded(false))}
          artTransitionName="g-phone-art"
          visualizer={simulatedVisualizer}
        />
      ) : (
        <div className="g-phone">
          <Glass level="thin" flat className="g-phone__content">
            <span className="ta-label">Album</span>
            <h1 className="ta-headline">{album?.title}</h1>
            <p className="ta-secondary">
              {album?.artist} · {album?.year} · 24-bit / 96 kHz
            </p>
            <TrackList label="Tracks">
              {album?.tracks.map((t, i) => (
                <TrackRow
                  key={t.title}
                  index={i + 1}
                  title={t.title}
                  durationSec={t.durationSec}
                  format="24/96"
                  current={t.title === p.track.title}
                />
              ))}
            </TrackList>
          </Glass>
          <div className="g-phone__dock">
            <MiniPlayer
              track={p.track}
              playing={p.playing}
              position={p.position}
              onPlayPause={p.onPlayPause}
              onExpand={() => withViewTransition(() => setExpanded(true))}
              signalPath={p.signalPath}
              artTransitionName="g-phone-art"
              volume={compactVolumeButton}
            />
            <TabBar label="Main">
              <TabItem icon={<Home size={20} />} label="Home" />
              <TabItem icon={<Library size={20} />} label="Library" active />
              <TabItem icon={<Search size={20} />} label="Search" />
              <TabItem icon={<Speaker size={20} />} label="Devices" />
            </TabBar>
          </div>
        </div>
      )}
    </div>
  );
}

function AdminFrame() {
  const [open, setOpen] = useState(false);
  const [page, setPage] = useState<"overview" | "streaming">("streaming");
  const [sessions, setSessions] = useState(demoSessions);
  return (
    <div className="g-frame g-frame--admin">
      <AmbientBackdrop src={generatedCover("server")} contained />
      <div className="g-admin">
        <Sidebar label="Server" header={<Wordmark />}>
          <NavItem
            icon={<Activity size={18} />}
            label="Overview"
            active={page === "overview"}
            onSelect={() => setPage("overview")}
          />
          <NavItem
            icon={<Radio size={18} />}
            label="Now streaming"
            meta={sessions.length}
            active={page === "streaming"}
            onSelect={() => setPage("streaming")}
          />
          <NavItem icon={<FolderOpen size={18} />} label="Library folders" />
          <NavItem icon={<AudioLines size={18} />} label="Scans" />
          <NavItem icon={<Users size={18} />} label="Users" />
          <NavItem icon={<Settings size={18} />} label="Settings" />
        </Sidebar>
        <Glass level="thin" flat className="g-admin__main">
          {page === "streaming" ? (
            <>
              <header className="g-page-head">
                <div>
                  <span className="ta-label">Server</span>
                  <h1 className="ta-headline">Now streaming</h1>
                </div>
              </header>
              <NowStreaming
                sessions={sessions}
                onStop={(id) => setSessions((s) => s.filter((x) => x.id !== id))}
                onShowSignalPath={() => setOpen(true)}
              />
            </>
          ) : (
            <>
              <header className="g-page-head">
                <div>
                  <span className="ta-label">Server</span>
                  <h1 className="ta-headline">Overview</h1>
                </div>
                <Button variant="primary" icon={<Plus size={16} />}>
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
                  <span className="g-stat__value">{sessions.length}</span>
                  <span className="ta-secondary">open Now streaming for details</span>
                </Glass>
              </div>
            </>
          )}
        </Glass>
      </div>
      <Dialog open={open} onClose={() => setOpen(false)} title="Signal path" variant="sheet">
        <SignalPathPanel path={demoModifiedPath} hideLabel />
      </Dialog>
    </div>
  );
}

function FlyoutFrame({ empty = false }: { empty?: boolean }) {
  const p = useDemoPlayer(2);
  const palette = useArtPalette(p.track.artUrl);
  const [pinned, setPinned] = useState(empty);
  const [shuffle, setShuffle] = useState(false);
  const [repeat, setRepeat] = useState<"off" | "all" | "one">("off");
  const noop = () => {};
  // With "Glow behind the cover" on, the cover lights the mini player too.
  const frame = useRef<HTMLDivElement>(null);
  const { glow } = useMaterials();
  useReactiveGlow(frame, simulatedVisualizer, 30);
  return (
    <div ref={frame} className="g-frame g-frame--corner ta-art" style={artStyle(palette)}>
      <AmbientBackdrop src={p.track.artUrl} contained />
      <PlayerFlyout
        className="g-flyout"
        glow={glow !== "off"}
        track={empty ? null : p.track}
        playing={p.playing}
        position={p.position}
        onSeek={p.onSeek}
        onPlayPause={p.onPlayPause}
        onPrevious={p.onPrevious}
        onNext={p.onNext}
        shuffle={shuffle}
        onShuffle={() => setShuffle((v) => !v)}
        repeat={repeat}
        onRepeat={() => setRepeat((r) => (r === "off" ? "all" : r === "all" ? "one" : "off"))}
        signalPath={p.signalPath}
        onOpenSignalPath={noop}
        outputName="USB DAC"
        onOpenOutput={noop}
        next={p.nextTrack ? { title: p.nextTrack.title, artist: p.nextTrack.artist } : null}
        pinned={pinned}
        onPin={setPinned}
        onClose={noop}
        onOpenApp={noop}
      />
    </div>
  );
}

function GlowChoice() {
  const { glow } = useMaterials();
  return (
    <div className="g-glow-choice">
      <SelectField
        label="Glow behind the cover"
        options={[
          { value: "off", label: "Off" },
          { value: "subtle", label: "Subtle" },
          { value: "lively", label: "Lively" },
        ]}
        value={glow}
        onChange={(e) => updateMaterials({ glow: e.target.value as GlowLevel })}
      />
    </div>
  );
}

function Swatch({ name, value }: { name: string; value: string }) {
  return (
    <div className="g-swatch">
      <span className="g-swatch__chip" style={{ background: value }} />
      <span className="g-swatch__name">{name}</span>
      <span className="ta-data ta-tertiary">{value}</span>
    </div>
  );
}

function Gallery() {
  const c = tokens.color;
  const heroArt = coverFor(demoAlbums[0] ?? { artist: "", title: "" });
  return (
    <>
      <a className="ta-skip-link" href="#main">
        Skip to content
      </a>
      <AmbientBackdrop src={heroArt} />
      <main id="main" className="g-page">
        <header className="g-hero">
          <Wordmark />
          <h1 className="ta-display g-hero__title">Smoked acrylic, lit by the record.</h1>
          <p className="g-hero__lede ta-secondary">
            One design language for the Tonearm server, desktop app and mobile app. Surfaces are
            tinted glass that takes on the colours of the album playing. Colour that means something
            is reserved for the Signal Path.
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
            Select the track in the player bar to open Now Playing, with lyrics, queue, details and
            the Signal Path. Skip tracks to see the light, glass tint and background follow the
            album.
          </p>
          <DesktopFrame />
        </section>

        <div className="g-split">
          <section className="g-section" aria-labelledby="mobile">
            <h2 id="mobile" className="ta-title">
              Mobile
            </h2>
            <p className="ta-secondary">
              Tap the mini player to open Now Playing. Swipe down on its top edge to close. The
              visualizer and the glow run on a simulated feed here.
            </p>
            <GlowChoice />
            <MobileFrame />
          </section>
          <section className="g-section" aria-labelledby="you">
            <h2 id="you" className="ta-title">
              You
            </h2>
            <p className="ta-secondary">
              Favourites, history, stats, mixes and the smart playlist editor.
            </p>
            <YouDemo />
          </section>
          <section className="g-section" aria-labelledby="sound">
            <h2 id="sound" className="ta-title">
              Sound
            </h2>
            <p className="ta-secondary">
              EQ and crossfeed for one output, and crossfade. The phone frame shows the compact
              editor.
            </p>
            <SoundDemo />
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
              <SignalPathPanel path={demoModifiedPath} />
            </Glass>
          </section>
        </div>

        <section className="g-section" aria-labelledby="mini">
          <h2 id="mini" className="ta-title">
            Mini player
          </h2>
          <p className="ta-secondary">
            Opens above the tray on Windows and in a corner of the screen on Wayland. Unpinned, it
            closes when you click elsewhere; Keep open leaves it on screen.
          </p>
          <div className="g-split">
            <FlyoutFrame />
            <FlyoutFrame empty />
          </div>
        </section>

        <section className="g-section" aria-labelledby="server">
          <h2 id="server" className="ta-title">
            Server admin
          </h2>
          <p className="ta-secondary">
            Now streaming shows every active stream: who, on which device, what is playing, and
            exactly what the server sends.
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
    </>
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

initializeMaterials();
createRoot(root).render(
  <StrictMode>
    <Gallery />
  </StrictMode>,
);
