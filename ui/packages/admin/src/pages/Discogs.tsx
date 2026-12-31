/** Discogs: the server's connection, and matching an album to its edition. */
import { useEffect, useState } from "react";
import { Disc3 } from "lucide-react";
import {
  Button,
  DISCOGS_NOTICE,
  Dialog,
  DiscogsAttribution,
  DiscogsDetails,
  Glass,
  TextField,
  discogsSummary,
  type DiscogsCandidate,
  type DiscogsRelease,
  type IntegrationStatus,
} from "@tonearm/design";
import { api, errorMessage } from "../api";

/** Null while loading, on older servers and for people who can't manage it. */
function useDiscogs() {
  const [linked, setLinked] = useState<boolean | null>(null);
  useEffect(() => {
    let live = true;
    api.integrations.status().then(
      (s: Partial<IntegrationStatus> | undefined) =>
        live && setLinked(s?.discogs?.canManage ? s.discogs.linked : null),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  return [linked, setLinked] as const;
}

/** The connection card in Providers. */
export function DiscogsCard() {
  const [linked, setLinked] = useDiscogs();
  const [dialog, setDialog] = useState<"link" | "unlink" | null>(null);
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  if (linked === null) return null;
  const close = () => {
    setDialog(null);
    setToken("");
    setError("");
  };
  const run = async (action: () => Promise<{ linked: boolean }>) => {
    setBusy(true);
    setError("");
    try {
      setLinked((await action()).linked);
      close();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const problem = error && (
    <p className="admin-error" role="alert">
      {error}
    </p>
  );
  return (
    <Glass as="section" className="admin-panel admin-provider" aria-labelledby="discogs-title">
      <div className="admin-provider__text">
        <div className="admin-provider-title">
          <Disc3 size={22} />
          <div>
            <h2 className="ta-title" id="discogs-title">
              Discogs
            </h2>
            <p className="ta-secondary">{linked ? "Connected" : "Not connected"}</p>
          </div>
        </div>
        <p className="ta-secondary">
          Credits, labels and track lists for the exact edition of an album.{" "}
          {linked
            ? "Open an album in Library to match it."
            : "Connect once for the whole server, then match albums in Library."}
        </p>
      </div>
      <div className="admin-tile__actions">
        <Button
          size="sm"
          aria-label={linked ? "Replace the Discogs token" : "Connect Discogs"}
          onClick={() => setDialog("link")}
        >
          {linked ? "Replace token" : "Connect"}
        </Button>
        {linked && (
          <Button
            size="sm"
            variant="ghost"
            aria-label="Disconnect Discogs"
            onClick={() => setDialog("unlink")}
          >
            Disconnect
          </Button>
        )}
      </div>
      <Dialog
        open={dialog === "link"}
        onClose={close}
        title={linked ? "Replace the Discogs token" : "Connect Discogs"}
      >
        <form
          className="admin-stack"
          autoComplete="off"
          onSubmit={(e) => {
            e.preventDefault();
            const secret = token.trim();
            if (!secret || busy) return;
            setToken("");
            void run(() => api.integrations.discogsLink(secret));
          }}
        >
          <p className="ta-secondary">
            Make a personal access token in your{" "}
            <a href="https://www.discogs.com/settings/developers" target="_blank" rel="noreferrer">
              Discogs developer settings
            </a>
            . Your server keeps it and never shows it again.
          </p>
          <TextField
            label="Personal access token"
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={token}
            disabled={busy}
            onChange={(e) => setToken(e.target.value)}
          />
          {problem}
          <div className="admin-row admin-row--start">
            <Button type="submit" variant="primary" disabled={busy || !token.trim()}>
              {busy ? "Checking…" : linked ? "Replace token" : "Connect"}
            </Button>
            <Button variant="ghost" onClick={close}>
              Cancel
            </Button>
          </div>
          <p className="admin-note">{DISCOGS_NOTICE}</p>
        </form>
      </Dialog>
      <Dialog
        open={dialog === "unlink"}
        onClose={close}
        title="Disconnect Discogs?"
        actions={
          <>
            <Button onClick={close}>Cancel</Button>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => void run(() => api.integrations.discogsUnlink())}
            >
              Disconnect
            </Button>
          </>
        }
      >
        <p className="ta-secondary">
          This removes the token and every album match on this server, for everyone. If you connect
          again you’ll need to match the albums again.
        </p>
        {problem}
      </Dialog>
    </Glass>
  );
}

const candidateFacts = (c: DiscogsCandidate) =>
  [c.year, c.country, c.formats.join(", "), c.labels.join(", "), c.catalogueNumber]
    .filter(Boolean)
    .join(" · ");

/** Search, preview, then confirm the edition of one album. Give it the album as its key. */
export function DiscogsMatch({ albumId, title }: { albumId: number; title: string }) {
  const [linked] = useDiscogs();
  const [matched, setMatched] = useState<DiscogsRelease | null>(null);
  const [items, setItems] = useState<DiscogsCandidate[] | null>(null);
  const [preview, setPreview] = useState<DiscogsRelease | null>(null);
  const [number, setNumber] = useState("");
  const [removing, setRemoving] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  if (!linked) return null;
  const run = async (what: string, action: () => Promise<void>) => {
    setBusy(what);
    setError("");
    try {
      await action();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy("");
    }
  };
  const open = (id: number) =>
    void run("Loading the release…", async () =>
      setPreview((await api.integrations.discogsPreview(id)).release),
    );
  const match = (id: number | null) =>
    void run("Saving…", async () => {
      setMatched((await api.integrations.discogsMatch(albumId, id)).release);
      setPreview(null);
      setItems(null);
      setNumber("");
      setRemoving(false);
    });
  const typed = Number(number);
  return (
    <details
      className="admin-lookup"
      onToggle={(e) => {
        if (e.currentTarget !== e.target || !e.currentTarget.open) return;
        void run("Loading…", async () => {
          setMatched((await api.integrations.discogsRelease(albumId)).release);
          setLoaded(true);
        });
      }}
    >
      <summary>Discogs edition</summary>
      <div className="admin-stack">
        {preview ? (
          <>
            <div>
              <h3 className="ta-title">{preview.title}</h3>
              <p className="ta-secondary">{discogsSummary(preview)}</p>
            </div>
            <DiscogsDetails release={preview} heading="h4" />
            <div className="admin-row admin-row--start">
              <Button variant="primary" disabled={!!busy} onClick={() => match(preview.id)}>
                Use this edition
              </Button>
              <Button variant="ghost" disabled={!!busy} onClick={() => setPreview(null)}>
                Back
              </Button>
            </div>
          </>
        ) : (
          <>
            {matched ? (
              <div className="admin-stack">
                <p>
                  Matched to <strong>{matched.title}</strong>
                  <br />
                  <span className="ta-secondary">{discogsSummary(matched)}</span>
                </p>
                <DiscogsAttribution url={matched.url} title={matched.title} />
                <div className="admin-row admin-row--start">
                  <Button size="sm" disabled={!!busy} onClick={() => setPreview(matched)}>
                    Show details
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={!!busy}
                    onClick={() => setRemoving(true)}
                  >
                    Remove match
                  </Button>
                </div>
              </div>
            ) : (
              loaded && (
                <p className="ta-secondary">
                  Not matched. Choose the edition you own and everyone sees its credits and track
                  list in the app. Your files don’t change.
                </p>
              )
            )}
            <div className="admin-inline-form admin-discogs-find">
              <TextField
                label="Release number"
                hint="From the address of a release page on Discogs. Master numbers don’t work."
                inputMode="numeric"
                value={number}
                onChange={(e) => setNumber(e.target.value.replace(/\D/g, ""))}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && typed > 0 && !busy) open(typed);
                }}
              />
              <Button disabled={!!busy || !(typed > 0)} onClick={() => open(typed)}>
                Preview
              </Button>
              <Button
                disabled={!!busy}
                title="Sends the album’s title and artist to Discogs"
                onClick={() =>
                  void run("Searching Discogs…", async () =>
                    setItems((await api.integrations.discogsSearch(albumId)).items),
                  )
                }
              >
                Search Discogs
              </Button>
            </div>
            {items?.length === 0 && (
              <p className="ta-secondary">
                Discogs has nothing for this title and artist. Try a release number.
              </p>
            )}
            {!!items?.length && (
              <>
                <ul
                  className="admin-changes"
                  role="list"
                  aria-label={`Discogs releases for ${title}`}
                >
                  {items.map((c) => (
                    <li key={c.id} className="admin-snapshot">
                      <span className="admin-discogs-item">
                        <span>{c.title}</span>
                        <span className="ta-secondary">{candidateFacts(c)}</span>
                        <DiscogsAttribution url={c.url} title={c.title} />
                      </span>
                      <Button
                        size="sm"
                        aria-label={`Preview ${c.title}, ${candidateFacts(c)}`}
                        disabled={!!busy}
                        onClick={() => open(c.id)}
                      >
                        Preview
                      </Button>
                    </li>
                  ))}
                </ul>
              </>
            )}
            {(matched || !!items?.length) && <p className="admin-note">{DISCOGS_NOTICE}</p>}
          </>
        )}
        {busy && (
          <p role="status" className="ta-secondary">
            {busy}
          </p>
        )}
        {error && (
          <p className="admin-error" role="alert">
            {error}
          </p>
        )}
      </div>
      <Dialog
        open={removing}
        onClose={() => setRemoving(false)}
        title="Remove the Discogs match?"
        actions={
          <>
            <Button onClick={() => setRemoving(false)}>Cancel</Button>
            <Button variant="primary" disabled={!!busy} onClick={() => match(null)}>
              Remove match
            </Button>
          </>
        }
      >
        <p className="ta-secondary">
          The edition’s credits and track list stop showing for everyone. Your files don’t change.
        </p>
      </Dialog>
    </details>
  );
}
