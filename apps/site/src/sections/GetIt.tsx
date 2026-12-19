import { memo } from "react";
import { Glass } from "@tonearm/design";
import { repoFile } from "../links";

const compose = `services:
  tonearm:
    image: ghcr.io/azazel55605/tonearm:latest
    container_name: tonearm
    restart: unless-stopped
    network_mode: host
    volumes:
      - ./config:/config
      - /path/to/music:/music:ro`;

export const GetIt = memo(function GetIt() {
  return (
    <section id="get-it" className="site-section" aria-labelledby="get-it-title">
      <div className="site-section__intro">
        <h2 id="get-it-title" className="ta-headline">
          Get Tonearm
        </h2>
        <p className="ta-secondary">
          Start the server with Docker Compose, open its admin page on port 8350 to scan your
          library, then connect an app.
        </p>
      </div>
      <div className="site-get">
        <Glass level="regular" className="site-get__card">
          <h3 className="ta-title">The server</h3>
          <pre className="site-code" tabIndex={0}>
            <code>{compose}</code>
          </pre>
          <a href={repoFile("docker-compose.example.yml")}>See the full Compose example</a>
        </Glass>
        <Glass level="regular" className="site-get__card">
          <h3 className="ta-title">The apps</h3>
          <p className="ta-secondary">
            Ready-made downloads are coming. Until then, the Linux, Windows and Android apps can be
            built from the repository.
          </p>
          <a href={repoFile("docs/development.md")}>Build the apps from source</a>
        </Glass>
      </div>
    </section>
  );
});
