import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { AndroidAudioDiagnostics, AndroidOutputSettings } from "./AndroidAudio";
import { outputs, type AndroidAudioReport } from "./bridge";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it("restores the saved driver and changes the rate cap without losing it", async () => {
  const saved = { mode: "hires" as const, maxRate: 192000, aaudioAvailable: true };
  vi.spyOn(outputs, "androidSettings").mockResolvedValue(saved);
  const configure = vi
    .spyOn(outputs, "configureAndroid")
    .mockResolvedValue({ ...saved, maxRate: 96000 });
  render(<AndroidOutputSettings />);
  const driver = await screen.findByLabelText("Playback mode");
  expect(driver.textContent).toContain("High-resolution AudioTrack");
  fireEvent.click(screen.getByRole("combobox", { name: "Maximum PCM rate" }));
  fireEvent.click(screen.getByRole("option", { name: "96 kHz" }));
  await waitFor(() => expect(configure).toHaveBeenCalledWith("hires", 96000));
  await waitFor(() =>
    expect(screen.getByLabelText("Maximum PCM rate").textContent).toContain("96 kHz"),
  );
});

it("distinguishes Android PCM, Bluetooth codec and measured zero underruns in a copyable report", async () => {
  const report: AndroidAudioReport = {
    settings: { mode: "auto", maxRate: 0, aaudioAvailable: true },
    playback: { state: "playing", source: "FLAC · 24-bit / 384 kHz", networkAheadMs: 12500 },
    casting: false,
    focus: "Granted",
    volume: 8,
    maxVolume: 15,
    muted: false,
    stream: {
      mode: "auto",
      active: true,
      backend: "AudioTrack",
      requested: "Android system output",
      name: "Test headphones",
      transport: "Bluetooth",
      rate: 48000,
      bits: 16,
      channels: 2,
      floating: false,
      sharing: "Shared",
      queuedMs: 313,
      bufferMs: 400,
      capacityMs: 404,
      underruns: 0,
      writtenFrames: 96000,
      playedFrames: 80976,
      maxFeedGapMs: 2,
    },
  };
  vi.spyOn(outputs, "diagnostics").mockResolvedValue(report);
  const copy = vi.spyOn(outputs, "copyAudioReport").mockResolvedValue(undefined);
  render(<AndroidAudioDiagnostics />);
  await screen.findByText("48 kHz · 16-bit · 2 ch");
  expect(screen.getByText("Underruns").nextElementSibling?.textContent).toBe("0");
  expect(screen.getByText("Hardware PCM").nextElementSibling?.textContent).toBe(
    "Unreported by Android",
  );
  expect(screen.getByText("12.5 s")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Copy audio report" }));
  await waitFor(() => expect(copy).toHaveBeenCalledWith(JSON.stringify(report, null, 2)));
  copy.mockRejectedValueOnce(new Error("Clipboard unavailable"));
  fireEvent.click(screen.getByRole("button", { name: "Copy audio report" }));
  const fallback = (await screen.findByRole("textbox", {
    name: "Audio report",
  })) as HTMLTextAreaElement;
  expect(JSON.parse(fallback.value)).toEqual(report);
});
