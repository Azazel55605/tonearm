import { MaterialSettings } from "@tonearm/design";

export function Settings({ artUrl }: { artUrl?: string | undefined }) {
  return (
    <div className="app-settings">
      <header className="app-head">
        <h1 className="ta-headline">Settings</h1>
      </header>
      <MaterialSettings artUrl={artUrl} />
    </div>
  );
}
