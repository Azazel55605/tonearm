import { useState, type FormEvent } from "react";
import { HardDrive, Server } from "lucide-react";
import { Checkbox, TextField } from "@tonearm/design";
import { errorText, server, type ServerInfo } from "../bridge";
import { tvTextField } from "../tvRemote";

/** Sign in with the remote. Each field opens the native TV editor on OK. */
export function TvConnect({
  onConnected,
  onDeviceLibrary,
}: {
  onConnected: (info: ServerInfo) => void;
  onDeviceLibrary: () => void;
}) {
  const [url, setUrl] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [checkCertificate, setCheckCertificate] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      onConnected(await server.connect(url.trim(), username.trim(), password, checkCertificate));
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  };

  return (
    // `app-connect` lets the remote keep the cursor on Connect while signing in.
    <main className="tv tv-connect app-connect" data-full>
      <section className="tv-connect__intro" aria-labelledby="tv-connect-title">
        <span className="tv-wordmark">Tonearm</span>
        <h1 id="tv-connect-title" className="tv-connect__title">
          Connect to your server
        </h1>
        <p>
          Find the address on the server’s admin page, for example <code>nas.local:8350</code>.
        </p>
        <p className="tv-hint">
          Use the arrows to move. Press OK to type{window.__tonearmTVInput && ", then choose Done"}.
        </p>
        <p className="tv-hint">Playing local files requires a TV with a system folder picker.</p>
      </section>
      <form className="tv-connect__form" onSubmit={(e) => void submit(e)}>
        <TextField
          label="Server address"
          placeholder="nas.local:8350"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          autoComplete="url"
          data-tv-default
          {...tvTextField("address", url, setUrl)}
          required
        />
        <TextField
          label="Username"
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          autoComplete="username"
          {...tvTextField("username", username, setUsername)}
          required
        />
        <TextField
          label="Password"
          type="password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoComplete="current-password"
          {...tvTextField("password", password, setPassword)}
          required
        />
        <Checkbox
          checked={checkCertificate}
          onChange={(e) => setCheckCertificate(e.target.checked)}
          label="Check the server’s certificate"
          hint="Turn this off only for an HTTPS server with a certificate you made yourself."
        />
        {error && (
          <p className="tv-error" role="alert">
            {error}
          </p>
        )}
        <div className="tv-connect__actions">
          <button
            type="submit"
            className="tv-pill tv-pill--primary"
            aria-busy={busy}
            disabled={busy || !url.trim() || !username.trim() || !password}
          >
            <Server aria-hidden="true" size={20} />
            {busy ? "Connecting…" : "Connect"}
          </button>
          <button type="button" className="tv-pill" disabled={busy} onClick={onDeviceLibrary}>
            <HardDrive aria-hidden="true" size={20} />
            Use music on this device
          </button>
        </div>
      </form>
    </main>
  );
}
