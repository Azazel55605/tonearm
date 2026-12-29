import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  SAMPLE_LIMIT,
  mergeSamples,
  timelineEvents,
  timelineLanes,
  type PlaybackSample,
} from "../timeline";
import { Dialog } from "./Dialog";
import { PlaybackTimeline, ReportPreview } from "./PlaybackTimeline";

afterEach(cleanup);

type Entry = [PlaybackSample["metric"], number, number?];
const trace = (entries: Entry[], session = "a") =>
  entries.map(([metric, value, atMs], i): PlaybackSample => ({
    seq: i + 1,
    atMs: atMs ?? i * 1000,
    session,
    metric,
    value,
  }));

describe("Playback traces", () => {
  it("merge by sequence, in order and within the limit", () => {
    const [a, b, c] = trace([
      ["playing", 0],
      ["positionMs", 1],
      ["mark", 0],
    ]) as [PlaybackSample, PlaybackSample, PlaybackSample];
    expect(mergeSamples([a, c], [c, b]).map((s) => s.seq)).toEqual([1, 2, 3]);
    const many = trace(Array.from({ length: SAMPLE_LIMIT + 5 }, (_, i) => ["positionMs", i]));
    expect(mergeSamples([], many)).toHaveLength(SAMPLE_LIMIT);
    expect(mergeSamples([], many)[0]?.seq).toBe(6);
  });

  it("show buffered audio ahead of the playhead, never across tracks, and only what was measured", () => {
    const lanes = timelineLanes(
      trace([
        ["bufferedMs", 9000],
        ["positionMs", 1000],
        ["track", 0],
        ["positionMs", 0],
        ["encoderPermille", 1500],
        ["driftMs", -12],
      ]),
    );
    expect(lanes.map((l) => l.id)).toEqual(["headroom", "encoder", "drift", "position"]);
    expect(lanes[0]?.points).toEqual([{ atMs: 1000, value: 8000 }]);
    expect(lanes.map((l) => l.format(l.points[0]?.value ?? 0)).slice(1, 3)).toEqual([
      "1.50×",
      "−12 ms",
    ]);
  });

  it("list a repeated state, counter or format once", () => {
    const labels = timelineEvents(
      trace([
        ["playing", 0],
        ["playing", 5000],
        ["rateHz", 96000, 3000],
        ["channels", 2, 3001],
        ["bits", 24, 3002],
        ["underruns", 2],
        ["track", 0],
        ["underruns", 2],
        ["readStallMs", 1250],
        ["paused", 0],
      ]),
    ).map((e) => e.label);
    expect(labels).toEqual([
      "Playing",
      "Output format 96 kHz · 2 ch · 24-bit",
      "Output ran out of audio, 2 in total",
      "Track changed",
      "Waited 1.3 s for audio data",
      "Paused",
    ]);
  });
});

describe("Playback timeline", () => {
  const samples = trace([
    ["playing", 0],
    ["bufferedMs", 9000],
    ["positionMs", 1000],
    ["mark", 0],
  ]);

  it("previews everything, or the time around a chosen event until it expires", () => {
    const onPreview = vi.fn();
    const props = { onMark: vi.fn(), onPreview, empty: "Nothing yet" };
    const { rerender } = render(<PlaybackTimeline {...props} samples={samples} />);
    fireEvent.click(screen.getByRole("button", { name: "Preview report" }));
    expect(onPreview).toHaveBeenLastCalledWith();
    expect(screen.getByText("Buffered ahead").nextElementSibling?.textContent).toBe("8.0 s");
    const event = screen.getByRole("button", { name: /Glitch marked/ });
    fireEvent.click(event);
    expect(event.getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: /30 s around/ }));
    expect(onPreview).toHaveBeenLastCalledWith(4);
    rerender(
      <PlaybackTimeline {...props} samples={samples.map((s) => ({ ...s, seq: s.seq + 100 }))} />,
    );
    expect(screen.getByRole("status").textContent).toMatch(/older than/);
    expect(screen.queryByRole("button", { name: /30 s around/ })).toBeNull();
  });

  it("can mark before anything was recorded but has no report to show", () => {
    const onMark = vi.fn();
    render(
      <PlaybackTimeline samples={[]} onMark={onMark} onPreview={vi.fn()} empty="Nothing yet" />,
    );
    expect(screen.getByText("Nothing yet")).toBeTruthy();
    const preview = screen.getByRole("button", { name: "Preview report" }) as HTMLButtonElement;
    expect(preview.disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Mark glitch" }));
    expect(onMark).toHaveBeenCalled();
  });
});

describe("A report over a timeline dialog", () => {
  it("closes alone", () => {
    const closeTimeline = vi.fn();
    const closeReport = vi.fn();
    render(
      <Dialog open onClose={closeTimeline} title="Timeline">
        <ReportPreview text="[]" onClose={closeReport} actions={null} />
      </Dialog>,
    );
    const report = screen.getByLabelText("Report").closest("dialog") as HTMLDialogElement;
    for (const type of ["cancel", "close"])
      fireEvent(report, new Event(type, { bubbles: true, cancelable: true }));
    expect(closeReport).toHaveBeenCalled();
    expect(closeTimeline).not.toHaveBeenCalled();
  });
});
