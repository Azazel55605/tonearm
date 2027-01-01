import { memo } from "react";
import { Glass } from "@tonearm/design";
import { repo, repoFile } from "../links";

const parts = [
  {
    name: "Server",
    text: "A small service you run in Docker on a NAS or any Linux machine. It scans your folders, reads tags, cue sheets and artwork, and streams the original files to your apps. You manage it in the browser, where you can also play music.",
  },
  {
    name: "Engine",
    text: "The player inside every app, written in Rust. It decodes the music without changing it unless it has to, and reports every step it takes as the Signal Path.",
  },
  {
    name: "Apps",
    text: "Desktop, phone and TV apps built on the same engine. They play local files, stream from your server, and send playback to other speakers and players.",
  },
  {
    name: "Casting",
    text: "Plays to UPnP/DLNA speakers and Chromecast devices on your network, shows the cover and lyrics on a TV, and hands your queue to another Tonearm player with Tonearm Connect.",
  },
  {
    name: "Design system",
    text: "One shared set of colours, type and controls, so the apps, the server's admin page and this site look and work the same way.",
  },
];

export const HowItFits = memo(function HowItFits() {
  return (
    <section id="how-it-works" className="site-section" aria-labelledby="how-title">
      <div className="site-section__intro">
        <h2 id="how-title" className="ta-headline">
          How it fits together
        </h2>
        <p className="ta-secondary">
          Your music stays on your own server. The apps stream from it, play it untouched, and send
          it to the speakers you choose.
        </p>
      </div>
      <svg
        className="site-diagram"
        viewBox="0 0 640 160"
        role="img"
        aria-label="Your server streams to the apps, which play to receivers"
      >
        <g className="site-diagram__nodes">
          <rect x="8" y="50" width="160" height="60" rx="14" />
          <rect x="240" y="50" width="160" height="60" rx="14" />
          <rect x="472" y="50" width="160" height="60" rx="14" />
        </g>
        <g className="site-diagram__links">
          <path d="M168 80 H240" />
          <path d="M400 80 H472" />
        </g>
        <g className="site-diagram__flow" fill="none">
          <path d="M168 80 H240" />
          <path d="M400 80 H472" />
        </g>
        <g className="site-diagram__text">
          <text x="88" y="86">
            Your server
          </text>
          <text x="320" y="86">
            Apps
          </text>
          <text x="552" y="86">
            Receivers
          </text>
        </g>
      </svg>
      <div className="site-parts">
        {parts.map((p) => (
          <Glass key={p.name} level="thin" className="site-part">
            <h3 className="ta-title">{p.name}</h3>
            <p className="ta-secondary">{p.text}</p>
          </Glass>
        ))}
      </div>
      <p>
        <a href={repoFile("docs/PLAN.md")}>Read the project plan</a> or{" "}
        <a href={repo}>browse the code</a> for the technical details.
      </p>
    </section>
  );
});
