import { AmbientBackdrop } from "@tonearm/design";
import { ArrowLeft } from "lucide-react";
import { Link } from "react-router";
import { repo } from "../links";

const updated = "19 December 2026";

export function Privacy() {
  return (
    <>
      <AmbientBackdrop />
      <main className="site site-page">
        <Link className="site-back" to="/">
          <ArrowLeft aria-hidden="true" size={16} />
          Tonearm
        </Link>
        <article className="site-prose">
          <h1 className="ta-display">Privacy</h1>
          <p className="ta-tertiary">Last updated {updated}</p>

          <h2 className="ta-headline">In short</h2>
          <p>
            Tonearm doesn't collect your data. There are no accounts with us, no telemetry, no
            analytics and no ads, and nothing is sold.
          </p>

          <h2 className="ta-headline">This website</h2>
          <p>
            This is a static page. It sets no cookies, tracks no one and loads nothing from other
            sites; even its fonts are served with the page.
          </p>
          <p>
            The site is hosted by Cloudflare. To deliver and protect it, Cloudflare processes
            technical data such as your IP address and details of each request. See{" "}
            <a href="https://www.cloudflare.com/privacypolicy/">Cloudflare's privacy policy</a>.
          </p>

          <h2 className="ta-headline">The apps and the server</h2>
          <p>
            Tonearm runs on your own devices. Your library, play history, settings and accounts stay
            on your server, not with us. The apps and the server connect only to:
          </p>
          <ul>
            <li>your Tonearm server,</li>
            <li>speakers and players on your network that you play to,</li>
            <li>
              streaming services you choose to sign in to, such as Tidal, YouTube Music and TuneIn.
              Their own privacy policies apply to what you do there.
            </li>
          </ul>

          <h2 className="ta-headline">GitHub</h2>
          <p>
            The source code and documentation are on GitHub. When you follow a link there,{" "}
            <a href="https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement">
              GitHub's privacy statement
            </a>{" "}
            applies.
          </p>

          <h2 className="ta-headline">Questions</h2>
          <p>
            Ask by <a href={`${repo}/issues`}>opening an issue on GitHub</a>. Issues are public, so
            please don't include personal details.
          </p>
        </article>
      </main>
    </>
  );
}
