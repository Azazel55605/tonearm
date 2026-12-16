import type { ReactNode } from "react";
import { MaterialSettings } from "@tonearm/design";

export function Settings({
  artUrl,
  downloads,
  device,
  server,
  desktop,
  playback,
  streaming,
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
  /** Desktop: background playback, the mini player and keyboard shortcuts. */
  desktop?: ReactNode;
  /** Crossfade, the end of the queue and Tonearm Connect. */
  playback?: ReactNode;
  /** YouTube Music and TuneIn preferences for this account. */
  streaming?: ReactNode;
  /** Phones: Diagnostics and the server account, which have no tab of their own. */
  more?: ReactNode;
  /** Desktop: offer the cover glow settings for the mini player and the player bar. */
  miniPlayer?: boolean;
}) {
  return (
    <div className="app-settings">
      <header className="app-head">
        <h1 className="ta-headline">Settings</h1>
      </header>
      <div className="app-stacks">
        {/* Music and playback on the left; this app's windows and look on the right. */}
        <div className="app-stack">
          {server}
          {device}
          {downloads}
          {playback}
          {streaming}
        </div>
        <div className="app-stack">
          {desktop}
          <MaterialSettings artUrl={artUrl} miniPlayer={miniPlayer} playerBar={miniPlayer} />
          {more}
        </div>
      </div>
    </div>
  );
}
