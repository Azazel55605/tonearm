import { Compass, Disc3, Library, Settings, Speaker, User } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  MiniPlayer,
  NavItem,
  PlayerBar,
  Sidebar,
  TabBar,
  TabItem,
} from "@tonearm/design";
import { coverFor, demoAlbums } from "@tonearm/design/demo";
import type { DemoPlayer } from "../pages/Home";

const albums = demoAlbums.slice(0, 6);
const noop = () => {};

function Grid({ label }: { label: string }) {
  return (
    <AlbumGrid label={label}>
      {albums.map((a) => (
        <AlbumCard
          key={a.title}
          title={a.title}
          artist={a.artist}
          badge={a.badge}
          artUrl={coverFor(a)}
        />
      ))}
    </AlbumGrid>
  );
}

export function Apps({ player }: { player: DemoPlayer }) {
  return (
    <section id="apps" className="site-section" aria-labelledby="apps-title">
      <div className="site-section__intro">
        <h2 id="apps-title" className="ta-headline">
          Your library, everywhere
        </h2>
        <p className="ta-secondary">
          The apps for Linux, Windows, Android and Android TV play files on the device and stream
          your whole library from your server, in its original quality. Keep albums for offline
          listening, follow the lyrics, and pick up where you left off.
        </p>
      </div>
      <div className="site-apps">
        <figure className="site-frame site-frame--desktop" aria-label="The desktop app">
          <div className="site-desktop" inert>
            <Sidebar label="Library">
              <NavItem icon={<Library size={18} />} label="Library" active />
              <NavItem icon={<Disc3 size={18} />} label="Now playing" />
              <NavItem icon={<Speaker size={18} />} label="Output" />
              <NavItem icon={<Compass size={18} />} label="Discover" />
            </Sidebar>
            <div className="site-desktop__main">
              <Grid label="Albums on the desktop" />
            </div>
            <PlayerBar
              className="site-desktop__player"
              track={player.track}
              playing={player.playing}
              onPlayPause={player.onPlayPause}
              onPrevious={player.onPrevious}
              onNext={player.onNext}
              position={player.position}
              onSeek={player.onSeek}
              signalPath={player.signalPath}
              outputName="USB DAC"
            />
          </div>
        </figure>
        <figure className="site-frame site-frame--phone" aria-label="The phone app">
          <div className="site-phone" inert>
            <div className="site-phone__content">
              <Grid label="Albums on the phone" />
            </div>
            <MiniPlayer
              track={player.track}
              playing={player.playing}
              position={player.position}
              onPlayPause={player.onPlayPause}
              onExpand={noop}
              signalPath={player.signalPath}
            />
            <TabBar label="Main">
              <TabItem icon={<Library size={20} />} label="Library" active />
              <TabItem icon={<User size={20} />} label="You" />
              <TabItem icon={<Speaker size={20} />} label="Output" />
              <TabItem icon={<Settings size={20} />} label="Settings" />
            </TabBar>
          </div>
        </figure>
      </div>
    </section>
  );
}
