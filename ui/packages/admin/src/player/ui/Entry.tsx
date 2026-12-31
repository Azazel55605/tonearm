import { useEffect, useState, useSyncExternalStore, type FormEvent } from "react";
import { AmbientBackdrop, Button, Glass, TextField, generatedCover } from "@tonearm/design";
import type { SessionStore } from "../session";
import { errorText } from "./data";
import type { Nav } from "./nav";
import { PlayerApp } from "./PlayerApp";

/** Sign-in, and everything that can stand in its way. */
export function Entry({ session, nav }: { session: SessionStore; nav: Nav }) {
  const view = useSyncExternalStore(session.subscribe, session.getSnapshot);
  if (view.status === "ready") {
    const { player } = view;
    // Keyed by login: nothing on screen outlives the account it belongs to.
    return (
      <PlayerApp key={player.api.session.context} player={player} session={session} nav={nav} />
    );
  }
  return (
    <>
      <AmbientBackdrop src={generatedCover("tonearm-player")} />
      <main className="player-entry">
        {view.status === "checking" && <Checking />}
        {view.status === "unavailable" && (
          <Glass level="thick" as="section" className="player-entry__card">
            <span className="player-wordmark">Tonearm</span>
            <h1 className="ta-title">Can't open the player</h1>
            <p className="ta-secondary" role="alert">
              {view.error}
            </p>
            <Button variant="primary" onClick={() => void session.restore()}>
              Try again
            </Button>
          </Glass>
        )}
        {view.status === "signedOut" && <SignIn session={session} expired={view.expired} />}
      </main>
    </>
  );
}

/** Says so only when the check takes a while. */
function Checking() {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setSlow(true), 500);
    return () => clearTimeout(timer);
  }, []);
  return (
    <p role="status" className="ta-secondary">
      {slow && "Checking your session…"}
    </p>
  );
}

function SignIn({ session, expired }: { session: SessionStore; expired: boolean }) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await session.login(username.trim(), password);
    } catch (err) {
      setPassword("");
      setError(errorText(err));
    }
    setBusy(false);
  };
  return (
    <Glass
      level="thick"
      as="section"
      className="player-entry__card"
      aria-labelledby="player-signin"
    >
      <span className="player-wordmark">Tonearm</span>
      <h1 id="player-signin" className="ta-title">
        Sign in to play
      </h1>
      <p className="ta-secondary">
        {expired
          ? "This tab was signed out, because the session ended or another account signed in."
          : "Use your account on this server. The music plays in this browser."}
      </p>
      <form className="player-form" onSubmit={(e) => void submit(e)}>
        <TextField
          label="Username"
          autoComplete="username"
          autoCapitalize="none"
          spellCheck={false}
          autoFocus
          required
          value={username}
          onChange={(e) => setUsername(e.target.value)}
        />
        <TextField
          label="Password"
          type="password"
          autoComplete="current-password"
          required
          value={password}
          onChange={(e) => setPassword(e.target.value)}
        />
        {error && (
          <p className="player-error" role="alert">
            {error}
          </p>
        )}
        <Button type="submit" variant="primary" disabled={busy}>
          {busy ? "Signing in…" : "Sign in"}
        </Button>
      </form>
    </Glass>
  );
}
