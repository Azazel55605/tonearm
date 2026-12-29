import { useCallback, useEffect, useRef, useState } from "react";
import {
  Button,
  Dialog,
  PlaybackTimeline,
  ReportPreview,
  type PlaybackSample,
} from "@tonearm/design";
import { ApiError, api } from "../api";

/** A session in the server's journal, and what to call it here. The name stays out of reports. */
export interface Trace {
  session: string;
  name: string;
}

const AROUND_MS = 30_000;

export function TraceDialog({ trace, onClose }: { trace: Trace | null; onClose: () => void }) {
  return (
    <Dialog
      open={trace !== null}
      onClose={onClose}
      title={trace ? `Timeline of ${trace.name}` : "Timeline"}
      className="admin-trace"
    >
      {trace && <TraceView key={trace.session} session={trace.session} />}
    </Dialog>
  );
}

function TraceView({ session }: { session: string }) {
  const [samples, setSamples] = useState<PlaybackSample[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<string | null>(null);
  const version = useRef(0);
  const refresh = useCallback(async () => {
    const v = ++version.current;
    const all = await api.diagnostics();
    if (v !== version.current) return;
    const mine = all.filter((s) => s.session === session);
    // Nothing new: keep the same list, so the chart isn't drawn again.
    setSamples((kept) =>
      kept?.at(-1)?.seq === mine.at(-1)?.seq && kept?.length === mine.length ? kept : mine,
    );
    setError(null);
  }, [session]);
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      if (!document.hidden)
        await refresh().catch((e: unknown) => {
          if (live) setError(e instanceof Error ? e.message : String(e));
        });
      if (live) timer = setTimeout(() => void poll(), 2000);
    };
    void poll();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [refresh]);
  const mark = async () => {
    setBusy(true);
    try {
      await api.markDiagnostics(session);
      await refresh();
    } catch (e) {
      setError(
        e instanceof ApiError && e.status === 404
          ? "The server no longer has measurements for this session."
          : e instanceof Error
            ? e.message
            : String(e),
      );
    } finally {
      setBusy(false);
    }
  };
  // The report is this text from here on, however the trace moves.
  const preview = (around?: number) => {
    const all = samples ?? [];
    const at = all.find((s) => s.seq === around)?.atMs;
    const part = at === undefined ? all : all.filter((s) => Math.abs(s.atMs - at) <= AROUND_MS);
    setReport(JSON.stringify(part, null, 2));
  };
  const download = () => {
    if (report === null) return;
    const url = URL.createObjectURL(new Blob([report], { type: "application/json" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `tonearm-timeline-${session}.json`;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  };
  return (
    <>
      <p className="ta-secondary">
        What the server measured. An app keeps its own buffer and output measurements in its
        Diagnostics.
      </p>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      <PlaybackTimeline
        samples={samples ?? []}
        busy={busy}
        empty={
          samples ? "Nothing measured yet. Measurements appear here during playback." : "Loading…"
        }
        onMark={() => void mark()}
        onPreview={preview}
      />
      <ReportPreview
        text={report}
        onClose={() => setReport(null)}
        actions={
          <Button variant="primary" onClick={download}>
            Download report
          </Button>
        }
      />
    </>
  );
}
