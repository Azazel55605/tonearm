/** The app's and the server's version, and news about a newer one. */
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { appInfo, errorText } from "./bridge";

export interface Updates {
  enabled: boolean;
  current: string;
  /** The newest version, only when it's newer than this one. */
  available: string | null;
  /** Its page on GitHub. */
  url: string;
  /** Whether a version was looked up since this was turned on. */
  checked: boolean;
}

export const versions = {
  server: () => invoke<string | null>("server_version"),
  /** The last known answer; `ask` looks it up now. Does nothing while turned off. */
  get: (ask = false) => invoke<Updates>("updates_get", { ask }),
  set: (enabled: boolean) => invoke<undefined>("updates_set", { enabled }),
};

const release = (version: string) => {
  const m = /^v?(\d+)\.(\d+)\.\d+/.exec(version);
  return m && [Number(m[1]), Number(m[2])];
};

/** What to do when app and server are from different releases. Patch versions fit together. */
export function mismatch(app: string, server: string): string | null {
  const a = release(app);
  const s = release(server);
  if (!a || !s) return null;
  const order = (a[0] ?? 0) - (s[0] ?? 0) || (a[1] ?? 0) - (s[1] ?? 0);
  if (!order) return null;
  return order > 0
    ? `Your server is older than this app (${server}, app ${app}). Update the server so everything works.`
    : `This app is older than your server (${app}, server ${server}). Update the app so everything works.`;
}

const TOLD = "tonearm.versions.told";

/** True the first time for each message, so a notice comes once per version. */
export function firstTime(what: string): boolean {
  try {
    const told = JSON.parse(localStorage.getItem(TOLD) ?? "[]") as unknown;
    const list = Array.isArray(told) ? told.filter((t) => typeof t === "string") : [];
    if (list.includes(what)) return false;
    localStorage.setItem(TOLD, JSON.stringify([...list, what].slice(-8)));
  } catch {
    // Without storage it may be said again after a restart.
  }
  return true;
}

/** Reads both versions. `server` asks the connected server; leave it off while offline. */
export function useVersions(server: boolean) {
  const [app, setApp] = useState<string | null>(null);
  const [serverVersion, setServerVersion] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void appInfo().then(
      (info) => live && setApp(info?.version ?? null),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  useEffect(() => {
    if (!server) return;
    let live = true;
    void versions.server().then(
      (v) => live && setServerVersion(v),
      // The connection status already says when the server can't be reached.
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [server]);
  const known = server ? serverVersion : null;
  return { app, server: known, mismatch: app && known ? mismatch(app, known) : null };
}

const CHECK_EVERY = 6 * 60 * 60 * 1000;

/** Looks for a newer version now and while the app stays open. The app asks GitHub once a day. */
export function useUpdateNews(tell: (version: string) => void) {
  useEffect(() => {
    let live = true;
    const look = () =>
      void versions.get().then(
        ({ available }) => {
          if (live && available && firstTime(`update ${available}`)) tell(available);
        },
        () => undefined,
      );
    look();
    const timer = setInterval(look, CHECK_EVERY);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [tell]);
}

/** The setting for update news and its last answer. */
export function useUpdates() {
  const [updates, setUpdates] = useState<Updates | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void versions.get().then(
      (u) => live && setUpdates(u),
      (e: unknown) => live && setError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, []);
  const run = useCallback(async (work: () => Promise<Updates>) => {
    setBusy(true);
    setError(null);
    try {
      setUpdates(await work());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }, []);
  return {
    updates,
    busy,
    error,
    check: () => run(() => versions.get(true)),
    toggle: (enabled: boolean) =>
      run(async () => {
        await versions.set(enabled);
        setUpdates((u) => u && { ...u, enabled, available: null, checked: false });
        return versions.get();
      }),
  };
}

/** What the last check found, in one line. */
export function updateText(u: Updates | null, busy: boolean): string | null {
  if (!u?.enabled) return null;
  if (busy) return "Looking for a new version…";
  if (u.available) return `Tonearm ${u.available} is available.`;
  return u.checked ? "You have the newest version." : null;
}
