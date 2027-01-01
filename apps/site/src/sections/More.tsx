import { memo } from "react";
import {
  Compass,
  DownloadCloud,
  House,
  QrCode,
  SlidersHorizontal,
  Trees,
  Users,
} from "lucide-react";

const features = [
  {
    icon: DownloadCloud,
    name: "Music without a connection",
    text: "Download albums, playlists or everything. Dynamic downloads can keep a changing selection of favourites and new music ready.",
  },
  {
    icon: Compass,
    name: "Discovery from your own shelves",
    text: "Mixes, radio and a yearly recap come from your library and your history, on your own server.",
  },
  {
    icon: Users,
    name: "Listening together",
    text: "Open a room, share a playlist or let guests request songs from their browser.",
  },
  {
    icon: SlidersHorizontal,
    name: "Sound the way you like it",
    text: "Equalizer, crossfeed, even loudness and smart fades. All of them start off, and the Signal Path shows when one is on.",
  },
  {
    icon: Trees,
    name: "Ambient sound",
    text: "34 generated sounds, from rain and a forest at dawn to a coffee shop. Mix your own and play them without a server.",
  },
  {
    icon: QrCode,
    name: "Music cards",
    text: "Print a card for an album and scan it with your phone to play it.",
  },
  {
    icon: House,
    name: "Part of your home",
    text: "Control players from Home Assistant, let Govee lights follow the music, or start a listening scene.",
  },
];

export const More = memo(function More() {
  return (
    <section id="more" className="site-section" aria-labelledby="more-title">
      <div className="site-section__intro">
        <h2 id="more-title" className="ta-headline">
          More than a play button
        </h2>
        <p className="ta-secondary">
          Everything here is included. There is no subscription and no account with us.
        </p>
      </div>
      <ul role="list" className="site-parts">
        {features.map(({ icon: Icon, name, text }) => (
          <li key={name} className="site-feature">
            <Icon size={22} aria-hidden="true" />
            <h3 className="ta-title">{name}</h3>
            <p className="ta-secondary">{text}</p>
          </li>
        ))}
      </ul>
    </section>
  );
});
