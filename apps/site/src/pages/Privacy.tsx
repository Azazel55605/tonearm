import { AmbientBackdrop } from "@tonearm/design";
import { ArrowLeft } from "lucide-react";
import { Link } from "react-router";
import { repo } from "../links";

const updated = "31 December 2026";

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
            Tonearm doesn't collect your data. There are no accounts with us, no telemetry, no
            analytics and no ads, and nothing is sold.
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
            Tonearm runs on your own devices. Your library, play history, settings and accounts stay
            on your server. The apps and server can connect to the following destinations.
          </p>
          <ul>
            <li>your Tonearm server,</li>
            <li>speakers and players on your network that you play to,</li>
            <li>
              streaming services and radio you choose to use, such as Tidal, YouTube Music and
              TuneIn, and the servers their music and stations play from. Their own privacy policies
              apply to what you do there.
            </li>
            <li>
              optional library services that your server administrator enables. MusicBrainz can
              receive artist and album names or music identifiers. Cover Art Archive and the
              Internet Archive receive release identifiers. LRCLIB receives the track title, artist,
              album and duration to find missing lyrics. These lookups are off by default.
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
