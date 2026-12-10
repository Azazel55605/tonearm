import type { ReactNode } from "react";
import { MaterialSettings } from "@tonearm/design";

export function Settings({
  artUrl,
  downloads,
}: {
  artUrl?: string | undefined;
  /** The Downloads section. */
  downloads?: ReactNode;
}) {
  return (
    <div className="app-settings">
      <header className="app-head">
        <h1 className="ta-headline">Settings</h1>
      </header>
      {downloads}
      <MaterialSettings artUrl={artUrl} />
    </div>
  );
}
