import type { ReactNode } from "react";
import { MaterialSettings } from "@tonearm/design";

export function Settings({
  artUrl,
  downloads,
  device,
  server,
}: {
  artUrl?: string | undefined;
  /** The Downloads section. */
  downloads?: ReactNode;
  /** Music on this device. */
  device?: ReactNode;
  /** Connecting a server, when the app is used without one. */
  server?: ReactNode;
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
          <MaterialSettings artUrl={artUrl} />
        </div>
      </div>
    </div>
  );
}
