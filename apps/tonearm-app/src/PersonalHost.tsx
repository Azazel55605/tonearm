/** Holds the tag sheet and note editor, and hands the personal library clients to every screen. */
import { useCallback, useMemo, useState, type ReactNode } from "react";
import { server, type SendMethod } from "./bridge";
import { useConnection, useConnectionMonitor } from "./connection";
import { NoteDialog } from "./Notes";
import { personal, type PersonalNote, type Subject, type TagTarget } from "./personal";
import { PersonalContext, type PersonalTools } from "./personalTools";
import type { PlaylistScope, Send } from "./playlists";
import { TagSheet } from "./Tags";

type Step =
  | { kind: "tag"; item: TagTarget; scope: PlaylistScope; title: string }
  | { kind: "note"; item: Subject; title: string; mine: PersonalNote | null };

export function PersonalHost({
  signedIn,
  sheet,
  make = personal,
  children,
}: {
  signedIn: boolean;
  /** Phone layout: the dialogs slide up as sheets. */
  sheet: boolean;
  /** For tests. */
  make?: typeof personal;
  children: ReactNode;
}) {
  const { status } = useConnection();
  const monitor = useConnectionMonitor();
  const online = signedIn && status !== "offline" && status !== "signedOut";
  const [version, setVersion] = useState(0);
  const [step, setStep] = useState<Step | null>(null);
  const changed = useCallback(() => setVersion((v) => v + 1), []);
  const apis = useMemo(() => {
    const send: Send = <T,>(method: SendMethod, path: string, body?: unknown) =>
      server.send<T>(method, path, body).catch((e: unknown) => {
        monitor?.report(e);
        throw e;
      });
    return { server: make("server", send), device: make("device") };
  }, [make, monitor]);
  const tools = useMemo<PersonalTools>(
    () => ({
      api: (scope) => (scope === "device" ? apis.device : online ? apis.server : null),
      version,
      changed,
      tag: (item, scope, title) => setStep({ kind: "tag", item, scope, title }),
      note: (item, title, mine) => setStep({ kind: "note", item, title, mine }),
      open: step !== null,
    }),
    [apis, online, version, changed, step],
  );
  const close = () => setStep(null);
  return (
    <PersonalContext.Provider value={tools}>
      {children}
      {step?.kind === "tag" && (
        <TagSheet
          item={step.item}
          scope={step.scope}
          title={step.title}
          sheet={sheet}
          onClose={close}
        />
      )}
      {step?.kind === "note" && (
        <NoteDialog
          item={step.item}
          title={step.title}
          mine={step.mine}
          sheet={sheet}
          onClose={close}
        />
      )}
    </PersonalContext.Provider>
  );
}
