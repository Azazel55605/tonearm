import { useState, type FormEvent } from "react";
import { Button, Glass, TextField } from "@tonearm/design";
import { ApiError, api, type Me } from "../api";

interface Props {
  /** First run: create the admin account instead of signing in. */
  setup: boolean;
  onSignedIn: (me: Me) => void;
}

export function SignIn({ setup, onSignedIn }: Props) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const mismatch = setup && confirm.length > 0 && confirm !== password;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (mismatch) return;
    setBusy(true);
    setError(null);
    try {
      const res = setup ? await api.setup(username, password) : await api.login(username, password);
      onSignedIn(res.user);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Something went wrong. Try again.");
      setBusy(false);
    }
  };

  return (
    <main className="admin-signin">
      <Glass
        level="thick"
        as="section"
        className="admin-signin__card"
        aria-labelledby="signin-title"
      >
        <span className="admin-wordmark">Tonearm</span>
        <h1 id="signin-title" className="ta-title">
          {setup ? "Create the admin account" : "Sign in"}
        </h1>
        {setup && (
          <p className="ta-secondary">
            This account manages the server: library folders, scans and other people&apos;s
            accounts.
          </p>
        )}
        <form className="admin-form" onSubmit={(e) => void submit(e)}>
          <TextField
            label="Username"
            autoComplete="username"
            autoCapitalize="none"
            required
            value={username}
            onChange={(e) => setUsername(e.target.value)}
          />
          <TextField
            label="Password"
            type="password"
            autoComplete={setup ? "new-password" : "current-password"}
            required
            minLength={setup ? 8 : undefined}
            hint={setup ? "At least 8 characters." : undefined}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
          />
          {setup && (
            <TextField
              label="Repeat password"
              type="password"
              autoComplete="new-password"
              required
              value={confirm}
              error={mismatch ? "The passwords don't match." : null}
              onChange={(e) => setConfirm(e.target.value)}
            />
          )}
          {error && (
            <p className="admin-error" role="alert">
              {error}
            </p>
          )}
          <Button type="submit" variant="primary" disabled={busy || mismatch}>
            {busy ? (setup ? "Creating…" : "Signing in…") : setup ? "Create account" : "Sign in"}
          </Button>
        </form>
      </Glass>
    </main>
  );
}
