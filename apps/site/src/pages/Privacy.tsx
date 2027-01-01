import { AmbientBackdrop } from "@tonearm/design";
import { ArrowLeft } from "lucide-react";
import { Link } from "react-router";
import { repo } from "../links";

const updated = "1 January 2027";

export function Privacy() {
  return (
    <>
      <AmbientBackdrop />
      <main className="site site-page">
        <Link className="site-back" to="/">
          <ArrowLeft aria-hidden="true" size={16} />
          Back to the home page
        </Link>
        <article className="site-prose">
          <h1 className="ta-display" tabIndex={-1}>
            Privacy
          </h1>
          <p className="ta-tertiary">Last updated {updated}</p>

          <h2 className="ta-title">In short</h2>
          <p>
            Tonearm has no central user accounts, telemetry, analytics or ads. We don’t sell your
            information. You can play music on your device without a server. Connecting to a server
            or enabling an integration changes who can receive your data.
          </p>

          <h2 className="ta-title">This website</h2>
          <p>
            This website sets no cookies and tracks no one. Your browser loads the pages, fonts and
            download list from this site. Our server checks GitHub for the latest release.
          </p>
          <p>
            The site is hosted by Cloudflare. To deliver and protect it, Cloudflare processes
            technical data such as your IP address and details of each request. See{" "}
            <a href="https://www.cloudflare.com/privacypolicy/">Cloudflare's privacy policy</a>.
          </p>

          <h2 className="ta-title">The apps and the server</h2>
          <p>
            Your device stores local music history, downloads and settings. If you connect to a
            Tonearm server, it manages your account, library and server listening history. Its
            administrator can see active streams. Other listeners can see what’s playing on shared
            speakers and in listening rooms. Paired Home Assistant installations can see track
            details if the administrator grants that permission.
          </p>
          <p>
            Searches and playback requests can go to providers you or your administrator enable,
            including TIDAL, YouTube Music, TuneIn and radio stations. Streaming searches can reach
            several enabled providers at once. The service and the hosts that deliver artwork and
            audio receive the requests. Their privacy policies apply.
          </p>
          <p>
            When you subscribe to a podcast, your server stores the feed and episode addresses
            encrypted and contacts the publisher to refresh the feed and fetch audio. A private
            subscription link can contain an access token. Treat it like a password. Casting can
            show the episode title to others in the room. The subscription link stays on the server
            during casting. Unsubscribe to stop future refreshes.
          </p>

          <h2 className="ta-title">Sharing what you play</h2>
          <p>
            ListenBrainz sharing is off by default. You can link an account for recommendations
            without sharing plays. If you turn sharing on in Settings → Integrations, your server
            sends newly counted plays, including the artist, title, album, time, Tonearm version and
            MusicBrainz recording ID when available. Sharing music stored only on a device requires
            a separate choice on that device.
          </p>
          <p>
            Pause history stops counting new plays on that player. Pending listens can still upload.
            Turning off sharing clears pending submissions. Unlinking also removes the account
            token. Neither action removes listens already sent to ListenBrainz.
          </p>
          <p>
            Discord Rich Presence is optional on desktop. It sends the current track title, artist,
            playback times and Tonearm process ID to the Discord app on your computer. Discord’s
            activity settings control who can see it. Pausing, stopping playback, pausing history or
            switching off the integration clears the activity.
          </p>

          <h2 className="ta-title">Looking up music</h2>
          <p>Server administrators can enable optional lookups. These are off by default.</p>
          <ul>
            <li>
              MusicBrainz can receive artist and album names or music identifiers. Cover Art Archive
              and the Internet Archive receive release identifiers. LRCLIB receives the track title,
              artist, album and duration to find missing lyrics.
            </li>
            <li>
              AcoustID receives an existing track ID or an audio fingerprint and duration. Tonearm
              reads a fingerprint from the file or computes it locally. The audio itself stays on
              your server for this lookup.
            </li>
            <li>
              Discogs receives the album title and artist for searches and a release ID when
              fetching an edition. Confirmed matches are visible to other users of that server.
            </li>
          </ul>

          <h2 className="ta-title">Weather and the music map</h2>
          <p>
            Weather is off by default. If you enable it, Tonearm sends your place search or
            coordinates rounded to a tenth of a degree to{" "}
            <a href="https://open-meteo.com/">Open-Meteo</a>. Using your current location is
            optional. Tonearm asks for a single fix and keeps coordinates out of saved mixes and
            shared queues. Using weather in a shared room requires separate permission. You can turn
            weather off at any time.
          </p>
          <p>
            The Weather outside soundscape follows the forecast while it plays. During that time
            Tonearm sends the same rounded coordinates to Open-Meteo about every 20 minutes. It
            reads your location when you press Play or Check now, never in the background.
          </p>
          <p>
            For the music map, an administrator can look up individual artists, run a library pass
            or opt into automatic placement after scans. The server sends artist names or IDs and
            area IDs to MusicBrainz, and place names or GeoNames IDs to Open-Meteo. Saved artist
            origins are visible to people with access to that library.
          </p>

          <h2 className="ta-title">Music cards</h2>
          <p>
            On Android, Tonearm asks for camera access when you choose to scan a music card. It
            reads the QR code on your device and discards the camera frames. Only the card
            identifier goes to your Tonearm server to look up the card. Server administrators can
            view, edit, share, reprint and revoke cards, including private ones.
          </p>

          <h2 className="ta-title">GitHub</h2>
          <p>
            The source code and documentation are on GitHub. When you follow a link there,{" "}
            <a href="https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement">
              GitHub's privacy statement
            </a>{" "}
            applies.
          </p>
          <p>
            The app can tell you about new versions. This is off until you turn it on. It then asks
            GitHub once a day which release is the newest, and when you choose Check now. GitHub
            sees your IP address. The request contains nothing about you, your device, your version
            or your music. The app never downloads or installs an update by itself.
          </p>

          <h2 className="ta-title">Questions</h2>
          <p>
            Ask by <a href={`${repo}/issues`}>opening an issue on GitHub</a>. Issues are public, so
            please don't include personal details.
          </p>
        </article>
      </main>
    </>
  );
}
