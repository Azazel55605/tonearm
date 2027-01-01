import { useCallback, useEffect } from "react";
import { ExternalLink, ListChecks, RefreshCw } from "lucide-react";
import { Button, Checkbox, Glass } from "@tonearm/design";
import { useConnection } from "./connection";
import { useOpenLink } from "./links";
import { useNoticeStore } from "./notices";
import { firstTime, updateText, useUpdateNews, useUpdates, useVersions } from "./versions";

const UPDATE_HINT =
  "Asks GitHub once a day which version is the newest. Nothing about you or your music is sent, and nothing installs itself.";

/** Says once when app and server don't match, and once for each new version. */
export function VersionNotices({ onDetails }: { onDetails: () => void }) {
  const notices = useNoticeStore();
  const { mismatch } = useVersions(useConnection().status === "online");
  const tell = useCallback(
    (id: string, message: string) =>
      notices?.show({
        id,
        message,
        seconds: 20,
        action: { label: "Details", onSelect: onDetails },
      }),
    [notices, onDetails],
  );
  useEffect(() => {
    if (mismatch && firstTime(mismatch)) tell("version", mismatch);
  }, [mismatch, tell]);
  useUpdateNews(
    useCallback((version) => tell("update", `Tonearm ${version} is available.`), [tell]),
  );
  return null;
}

export function UpdateChoice({ state }: { state: ReturnType<typeof useUpdates> }) {
  return (
    <Checkbox
      label="Tell me about new versions"
      hint={UPDATE_HINT}
      checked={state.updates?.enabled ?? false}
      disabled={!state.updates || state.busy}
      onChange={(e) => void state.toggle(e.currentTarget.checked)}
    />
  );
}

/** Settings → About: versions, update news and the setup guide. */
export function AboutSection({ onSetup }: { onSetup: () => void }) {
  const { app, server, mismatch } = useVersions(useConnection().status === "online");
  const state = useUpdates();
  const openLink = useOpenLink();
  const { updates, busy, error } = state;
  const result = updateText(updates, busy);
  return (
    <div className="app-stacks">
      <Glass as="section" className="app-dl-settings" aria-labelledby="about-version">
        <h2 id="about-version" className="ta-title">
          Version
        </h2>
        <dl className="app-versions">
          <dt>This app</dt>
          <dd className="ta-data">{app ?? "—"}</dd>
          {server && (
            <>
              <dt>Your server</dt>
              <dd className="ta-data">{server}</dd>
            </>
          )}
        </dl>
        {mismatch && <p>{mismatch}</p>}
        <UpdateChoice state={state} />
        {result && <p role="status">{result}</p>}
        {error && (
          <p className="app-error" role="alert">
            {error}
          </p>
        )}
        {updates?.enabled &&
          (updates.available ? (
            <Button icon={<ExternalLink size={16} />} onClick={() => openLink(updates.url)}>
              Open download page
            </Button>
          ) : (
            <Button
              icon={<RefreshCw size={16} />}
              disabled={busy}
              onClick={() => void state.check()}
            >
              Check now
            </Button>
          ))}
      </Glass>
      <Glass as="section" className="app-dl-settings" aria-labelledby="about-setup">
        <h2 id="about-setup" className="ta-title">
          Setup guide
        </h2>
        <p className="ta-secondary">
          Add your music, choose where it plays and start something. Your settings stay as they are.
        </p>
        <Button icon={<ListChecks size={16} />} onClick={onSetup}>
          Open setup guide
        </Button>
      </Glass>
    </div>
  );
}
