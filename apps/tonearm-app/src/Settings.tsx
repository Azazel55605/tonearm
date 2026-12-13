import type { ReactNode } from "react";
import { MaterialSettings } from "@tonearm/design";

export function Settings({
  artUrl,
  downloads,
  device,
  server,
  desktop,
  playback,
  more,
  miniPlayer = false,
}: {
  artUrl?: string | undefined;
  /** The Downloads section. */
  downloads?: ReactNode;
  /** Music on this device. */
  device?: ReactNode;
  /** Connecting a server, when the app is used without one. */
  server?: ReactNode;
  /** Desktop: background playback and the mini player. */
  desktop?: ReactNode;
  /** Crossfade. */
  playback?: ReactNode;
  /** Phones: Diagnostics and the server account, which have no tab of their own. */
  more?: ReactNode;
  /** Desktop: offer to turn the cover glow off in the mini player. */
  miniPlayer?: boolean;
}) {
  return (
    <div className="app-settings">
      <header className="app-head">
        <h1 className="ta-headline">Settings</h1>
      </header>
      <div className="app-stacks">
        <div className="app-stack">
          {server}
          {device}
          {downloads}
        </div>
        <div className="app-stack">
          {playback}
          {desktop}
          <MaterialSettings artUrl={artUrl} miniPlayer={miniPlayer} />
          {more}
        </div>
      </div>
    </div>
  );
}
