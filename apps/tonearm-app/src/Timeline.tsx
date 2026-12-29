/** This device's playback trace in Diagnostics, and marking a glitch from Now Playing. */
import { useCallback, useEffect, useState } from "react";
import { Flag } from "lucide-react";
import {
  Button,
  Glass,
  IconButton,
  PlaybackTimeline,
  ReportPreview,
  mergeSamples,
  type PlaybackSample,
} from "@tonearm/design";
import { errorText } from "./bridge";
import { timeline } from "./continuity";
import { useNoticeStore } from "./notices";

export function TimelineCard() {
  const [samples, setSamples] = useState<PlaybackSample[] | null>(null);
  const [report, setReport] = useState<{ id: number; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    let after: number | undefined;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      if (!document.hidden) {
        try {
          const more = await timeline.get(after);
          if (!live) return;
          after = more.at(-1)?.seq ?? after;
          // Nothing new: keep the same list, so the chart isn't drawn again.
          setSamples((kept) => (kept && !more.length ? kept : mergeSamples(kept ?? [], more)));
        } catch (e) {
          if (live) setError(errorText(e));
        }
      }
      if (live) timer = setTimeout(() => void poll(), 1000);
    };
    void poll();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, []);
  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Glass as="section" level="regular" className="diag-card" aria-labelledby="timeline-title">
      <h2 id="timeline-title" className="ta-title">
        Playback timeline
      </h2>
      <p className="ta-secondary">
        Recorded on this device while music plays. Mark a glitch when you hear one, then look at
        what happened around it.
      </p>
      {error && !report && <p role="alert">{error}</p>}
      <PlaybackTimeline
        samples={samples ?? []}
        busy={busy}
        empty={samples ? "Nothing recorded yet. Play something on this device." : "Loading…"}
        onMark={() => void run(async () => setSamples(mergeSamples([], await timeline.mark())))}
        onPreview={(around) =>
          void run(async () => {
            setStatus(null);
            setReport(await timeline.preview(around));
          })
        }
      />
      <ReportPreview
        text={report?.text ?? null}
        onClose={() => {
          setReport(null);
          setError(null);
        }}
        status={error ?? status}
        actions={
          <Button
            variant="primary"
            disabled={busy}
            onClick={() =>
              report &&
              void run(async () => {
                const path = await timeline.export(report.id);
                setStatus(path ? `Saved to ${path}` : null);
              })
            }
          >
            Export report
          </Button>
        }
      />
    </Glass>
  );
}

/** Marks the moment in the timeline without leaving Now Playing. */
export function MarkGlitch({ narrow }: { narrow: boolean }) {
  const notices = useNoticeStore();
  const mark = useCallback(() => {
    timeline.mark().then(
      () =>
        notices?.show({ id: "mark", message: "Glitch marked. See the timeline in Diagnostics." }),
      (e: unknown) => notices?.show({ id: "mark", tone: "problem", message: errorText(e) }),
    );
  }, [notices]);
  return (
    <IconButton
      variant={narrow ? "ghost" : "glass"}
      label="Mark a glitch"
      icon={<Flag size={20} />}
      onClick={mark}
    />
  );
}
