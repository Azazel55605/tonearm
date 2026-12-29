import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { flatGraphic } from "../sound/graphic";
import { DEFAULT_NORMALIZATION, type EqPreset } from "../sound/types";
import { CrossfadeSetting } from "./CrossfadeSetting";
import { NormalizationSetting } from "./NormalizationSetting";
import { TrackDetails } from "./Details";
import { EqEditor } from "./EqEditor";
import { SoundCard } from "./SoundCard";
import { BandSheet } from "./BandSheet";
import { BandTable } from "./BandTable";
import { EqCurve } from "./EqCurve";
import { GraphicEq } from "./GraphicEq";
import { Segmented } from "./Segmented";

afterEach(cleanup);

const parametric: EqPreset = {
  id: "user:p",
  name: "P",
  preampDb: 0,
  autoHeadroom: true,
  graphic: false,
  bands: [
    { kind: "lowShelf", freqHz: 105, gainDb: 6.5, q: 0.7 },
    { kind: "peak", freqHz: 3200, gainDb: -2.6, q: 3 },
  ],
};

describe("EQ building blocks", () => {
  it("Segmented is a labelled radio group", () => {
    const onChange = vi.fn();
    render(
      <Segmented
        label="Crossfeed"
        options={[
          { value: "off", label: "Off" },
          { value: "light", label: "Light" },
        ]}
        value="off"
        onChange={onChange}
      />,
    );
    expect(screen.getByRole("radiogroup", { name: "Crossfeed" })).toBeTruthy();
    expect(screen.getByRole("radio", { name: "Off" })).toHaveProperty("checked", true);
    fireEvent.click(screen.getByRole("radio", { name: "Light" }));
    expect(onChange).toHaveBeenCalledWith("light");
  });

  it("the curve is one labelled image with a dot per band", () => {
    const { container } = render(<EqCurve preset={parametric} />);
    expect(screen.getByRole("img", { name: "EQ curve" })).toBeTruthy();
    expect(container.querySelectorAll(".ta-eq-curve__dot")).toHaveLength(2);
  });

  it("graphic sliders say their band and value, step 0.5 dB and reset on double-click", () => {
    const preset = flatGraphic("G");
    const onChange = vi.fn();
    render(<GraphicEq preset={preset} onChange={onChange} />);
    const slider = screen.getByRole("slider", { name: "125 Hz" });
    expect(slider.getAttribute("aria-valuetext")).toBe("125 Hz, 0.0 dB");
    expect(slider.getAttribute("step")).toBe("0.5");
    fireEvent.change(slider, { target: { value: "2" } });
    expect(onChange.mock.calls[0]?.[0].bands[2].gainDb).toBe(2);
    fireEvent.doubleClick(slider);
    expect(onChange.mock.calls[1]?.[0].bands[2].gainDb).toBe(0);
  });

  it("the band table edits, removes and adds bands", () => {
    const onChange = vi.fn();
    render(<BandTable preset={parametric} onChange={onChange} />);
    const gain = screen.getByRole("spinbutton", { name: "Band 2 gain in dB" });
    fireEvent.change(gain, { target: { value: "-4" } });
    fireEvent.blur(gain);
    expect(onChange.mock.calls[0]?.[0].bands[1].gainDb).toBe(-4);
    fireEvent.click(screen.getByRole("button", { name: "Remove band 1" }));
    expect(onChange.mock.calls[1]?.[0].bands).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Add band" }));
    expect(onChange.mock.calls[2]?.[0].bands).toHaveLength(3);
  });

  it("the phone band sheet steps a band's values", () => {
    const onChange = vi.fn();
    render(<BandSheet preset={parametric} onChange={onChange} />);
    fireEvent.click(screen.getByRole("button", { name: /^2 · Peak · 3.2 kHz · −2.6 dB$/ }));
    // jsdom has no showModal, so the sheet's content counts as hidden.
    fireEvent.click(screen.getByRole("button", { name: "Raise gain", hidden: true }));
    expect(onChange.mock.calls[0]?.[0].bands[1].gainDb).toBe(-2.1);
  });
});

describe("EQ editor", () => {
  const props = {
    bypass: false,
    onBypass: vi.fn(),
    onImport: vi.fn(),
    onExport: vi.fn(),
  };

  it("opens graphic presets with sliders and parametric ones with the table", () => {
    render(
      <EqEditor
        {...props}
        preset={flatGraphic("G")}
        builtin={false}
        onChange={vi.fn()}
        onSaveAs={vi.fn()}
      />,
    );
    expect(screen.getByRole("radio", { name: "Graphic" })).toHaveProperty("checked", true);
    expect(screen.getAllByRole("slider")).toHaveLength(11); // ten bands and the preamp
    cleanup();
    render(
      <EqEditor
        {...props}
        preset={parametric}
        builtin={false}
        onChange={vi.fn()}
        onSaveAs={vi.fn()}
      />,
    );
    expect(screen.getByRole("table")).toBeTruthy();
  });

  it("asks before converting a parametric preset to ten bands, and saves a copy", () => {
    const onSaveAs = vi.fn();
    render(
      <EqEditor
        {...props}
        preset={parametric}
        builtin={false}
        onChange={vi.fn()}
        onSaveAs={onSaveAs}
      />,
    );
    fireEvent.click(screen.getByRole("radio", { name: "Graphic" }));
    expect(
      screen.getByText("The curve will be approximated. The original preset stays as it is.", {
        ignore: false,
      }),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Convert", hidden: true }));
    expect(onSaveAs.mock.calls[0]?.[0].graphic).toBe(true);
    expect(onSaveAs.mock.calls[0]?.[0].name).toBe("P (10 bands)");
  });

  it("asks for a name before changing a built-in preset", () => {
    const onChange = vi.fn();
    const onSaveAs = vi.fn();
    render(
      <EqEditor
        {...props}
        preset={flatGraphic("Flat")}
        builtin
        onChange={onChange}
        onSaveAs={onSaveAs}
      />,
    );
    fireEvent.change(screen.getByRole("slider", { name: "1 kHz" }), { target: { value: "3" } });
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.change(screen.getByRole("textbox", { name: "Name", hidden: true }), {
      target: { value: "Mine" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save", hidden: true }));
    const saved = onSaveAs.mock.calls[0]?.[0];
    expect(saved.name).toBe("Mine");
    expect(saved.bands[5].gainDb).toBe(3);
    expect(saved.id).toMatch(/^user:/);
  });

  it("shows the preamp that is applied after auto headroom", () => {
    const boosted = flatGraphic("B");
    boosted.bands = boosted.bands.map((b, i) => (i === 0 ? { ...b, gainDb: 6 } : b));
    render(
      <EqEditor
        {...props}
        preset={boosted}
        builtin={false}
        onChange={vi.fn()}
        onSaveAs={vi.fn()}
      />,
    );
    expect(screen.getByText(/^Applied: −\d\.\d dB$/)).toBeTruthy();
  });
});

describe("Sound card and crossfade", () => {
  it("picks a preset and crossfeed for the output", () => {
    const onChange = vi.fn();
    render(
      <SoundCard
        outputName="USB DAC"
        builtins={[flatGraphic("Flat")]}
        presets={[parametric]}
        value={{ preset: null, bypass: false, crossfeed: "off" }}
        onChange={onChange}
        onEdit={vi.fn()}
        modified={false}
      />,
    );
    expect(screen.getByRole("heading", { name: "Sound on USB DAC" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Edit" })).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByRole("radio", { name: "Medium" }));
    expect(onChange).toHaveBeenCalledWith({ preset: null, bypass: false, crossfeed: "medium" });
    expect(screen.queryByText("Modified")).toBeNull();
  });

  it("says when the settings don't apply", () => {
    render(
      <SoundCard
        outputName="USB DAC"
        builtins={[]}
        presets={[]}
        value={{ preset: null, bypass: false, crossfeed: "light" }}
        onChange={vi.fn()}
        onEdit={vi.fn()}
        modified
        unavailable="Not applied while casting"
      />,
    );
    expect(screen.getByText("Not applied while casting")).toBeTruthy();
    expect(screen.getByText("Modified")).toBeTruthy();
  });

  it("can leave out Edit and offer a bypass instead, for another player's output", () => {
    const onChange = vi.fn();
    const onBypass = vi.fn();
    const { rerender } = render(
      <SoundCard
        outputName="USB DAC"
        builtins={[]}
        presets={[{ id: "harman", name: "Harman" }]}
        value={{ preset: null, bypass: false, crossfeed: "off" }}
        onChange={onChange}
        onBypass={onBypass}
        modified={false}
      />,
    );
    expect(screen.queryByRole("button", { name: "Edit" })).toBeNull();
    expect(screen.queryByRole("checkbox", { name: "Bypass EQ" })).toBeNull();
    rerender(
      <SoundCard
        outputName="USB DAC"
        builtins={[]}
        presets={[{ id: "harman", name: "Harman" }]}
        value={{ preset: "harman", bypass: false, crossfeed: "off" }}
        onChange={onChange}
        onBypass={onBypass}
        modified
      />,
    );
    fireEvent.click(screen.getByRole("checkbox", { name: "Bypass EQ" }));
    expect(onBypass).toHaveBeenCalledWith(true);
  });

  it("crossfade shows its length only when on", () => {
    const onChange = vi.fn();
    const { rerender } = render(
      <CrossfadeSetting value={{ enabled: false, seconds: 6 }} onChange={onChange} />,
    );
    expect(screen.queryByRole("slider")).toBeNull();
    fireEvent.click(screen.getByRole("checkbox", { name: /Crossfade between tracks/ }));
    expect(onChange).toHaveBeenCalledWith({ enabled: true, seconds: 6 });
    rerender(<CrossfadeSetting value={{ enabled: true, seconds: 6 }} onChange={onChange} />);
    const slider = screen.getByRole("slider", { name: "Crossfade length" });
    expect(slider.getAttribute("aria-valuetext")).toBe("6 seconds");
    expect(slider.getAttribute("min")).toBe("1");
    expect(slider.getAttribute("max")).toBe("15");
  });

  it("smart fades turn the length into a maximum and survive switching crossfade off", () => {
    const onChange = vi.fn();
    const fixed = { enabled: true, seconds: 1 };
    const { rerender } = render(
      <CrossfadeSetting value={fixed} onChange={onChange}>
        Only while on
      </CrossfadeSetting>,
    );
    const smart = screen.getByRole("checkbox", { name: /Smart fades/ }) as HTMLInputElement;
    expect(smart.checked).toBe(false);
    fireEvent.click(smart);
    expect(onChange).toHaveBeenLastCalledWith({ ...fixed, smart: true });

    rerender(<CrossfadeSetting value={{ ...fixed, smart: true }} onChange={onChange} />);
    const slider = screen.getByRole("slider", { name: "Maximum overlap" });
    expect(slider.getAttribute("aria-valuetext")).toBe("1 second");
    fireEvent.click(screen.getByRole("checkbox", { name: /Crossfade between tracks/ }));
    expect(onChange).toHaveBeenLastCalledWith({ enabled: false, seconds: 1, smart: true });

    rerender(
      <CrossfadeSetting value={{ ...fixed, enabled: false }} onChange={onChange} hint="Everywhere">
        Only while on
      </CrossfadeSetting>,
    );
    expect(screen.getByText("Everywhere")).toBeTruthy();
    expect(screen.queryByText("Only while on")).toBeNull();
  });
});

describe("Loudness normalization", () => {
  it("starts off and keeps the other choices when it's switched on or off", () => {
    const onChange = vi.fn();
    const kept = { ...DEFAULT_NORMALIZATION, source: "replayGain", targetLufs: -14 } as const;
    const { rerender } = render(<NormalizationSetting value={kept} onChange={onChange} />);
    expect(screen.queryByRole("slider", { name: "Target loudness" })).toBeNull();
    expect(screen.getByText("Plays every track at its own level.")).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: "Album" }));
    expect(onChange).toHaveBeenLastCalledWith({ ...kept, mode: "album" });

    rerender(<NormalizationSetting value={{ ...kept, mode: "auto" }} onChange={onChange} />);
    expect(screen.getByText(/no longer bit-perfect/)).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: "Off" }));
    expect(onChange).toHaveBeenLastCalledWith({ ...kept, mode: "off" });
  });

  it("previews the target while it moves and saves it when let go", () => {
    const onChange = vi.fn();
    const onPreview = vi.fn();
    const value = { ...DEFAULT_NORMALIZATION, mode: "track" } as const;
    render(<NormalizationSetting value={value} onChange={onChange} onPreview={onPreview} />);
    const slider = screen.getByRole("slider", { name: "Target loudness" });
    expect(slider.getAttribute("min")).toBe("-23");
    expect(slider.getAttribute("max")).toBe("-10");
    expect(screen.getByText("−18 LUFS")).toBeTruthy();
    fireEvent.change(slider, { target: { value: "-16" } });
    expect(onPreview).toHaveBeenLastCalledWith({ ...value, targetLufs: -16 });
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.keyUp(slider);
    expect(onChange).toHaveBeenLastCalledWith({ ...value, targetLufs: -16 });
    // Nothing left to save once it's done.
    fireEvent.blur(slider);
    expect(onChange).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("radio", { name: "ReplayGain" }));
    expect(onChange).toHaveBeenLastCalledWith({ ...value, source: "replayGain" });
    fireEvent.click(screen.getByRole("checkbox", { name: /Peak protection/ }));
    expect(onChange).toHaveBeenLastCalledWith({ ...value, peakProtection: false });
  });

  it("saves every step without a preview", () => {
    const onChange = vi.fn();
    const value = { ...DEFAULT_NORMALIZATION, mode: "track" } as const;
    render(<NormalizationSetting value={value} onChange={onChange} />);
    fireEvent.change(screen.getByRole("slider", { name: "Target loudness" }), {
      target: { value: "-20" },
    });
    expect(onChange).toHaveBeenLastCalledWith({ ...value, targetLufs: -20 });
  });
});

describe("Track details for loudness", () => {
  it("shows measured levels, an empty reading where missing, and whether ReplayGain plays", () => {
    const details = {
      title: "Quiet one",
      artist: "Artist",
      album: "Album",
      credits: [],
      file: {
        path: "/music/quiet.flac",
        codec: "FLAC",
        container: "FLAC",
        sizeBytes: 1000,
        bitrateKbps: 900,
        sampleRate: 44100,
        bitDepth: 16,
        channels: 2,
      },
      levels: { trackLufs: -9.4, trackPeakDb: 0, albumLufs: null, albumPeakDb: null },
      replayGain: { trackGainDb: -8.6, albumGainDb: null, trackPeak: 0.98, albumPeak: null },
    };
    const { rerender } = render(<TrackDetails details={details} />);
    const levels = screen.getByRole("region", { name: "Measured levels" });
    expect(levels.textContent).toContain("−9.4 LUFS");
    // Zero is a reading; missing album levels are empty.
    expect(levels.textContent).toContain("0.0 dBTP");
    expect(levels.textContent).toContain("Album loudness—");
    expect(screen.getByText(/aren't applied to this track now/)).toBeTruthy();
    rerender(<TrackDetails details={details} replayGainApplied />);
    expect(screen.getByText(/Playing at the level of these values/)).toBeTruthy();
  });
});
