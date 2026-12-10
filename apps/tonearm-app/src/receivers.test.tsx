import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ReceiverStatus } from "@tonearm/design";
import type { ReceiverEntry as Entry, Receivers } from "./Receivers";
import type { CastRoute as Route } from "./useCastPlayer";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const { ReceiverPage, sortReceivers } = await import("./Receivers");
const { OutputHub } = await import("./screens");

afterEach(cleanup);

function entry(name: string, status: ReceiverStatus, extra: Partial<Entry> = {}): Entry {
  return {
    target: {
      kind: "shared",
      id: name.length,
      device: { id: name, name, protocol: "chromecast", address: "192.0.2.1:8009" },
    },
    status,
    checked: true,
    lastSeen: null,
    connected: false,
    source: "server",
    ...extra,
  };
}

function route(): Route {
  return {
    target: null,
    busy: false,
    volume: 40,
    choose: vi.fn(() => Promise.resolve()),
    leave: vi.fn(() => Promise.resolve()),
    stop: vi.fn(),
    setVolume: vi.fn(),
  } as unknown as Route;
}

const receivers = { check: vi.fn(() => Promise.resolve()) } as unknown as Receivers;

function page(e: Entry, r = route()) {
  render(<ReceiverPage entry={e} route={r} receivers={receivers} queue={null} nowPlaying={null} />);
  return r;
}

describe("receivers list", () => {
  it("puts the connected receiver first and offline ones last", () => {
    const sorted = sortReceivers([
      entry("Offline", "offline"),
      entry("Busy", "busy"),
      entry("Free", "available"),
      entry("Mine", "available", { connected: true }),
      entry("Session", "playing"),
      entry("New", "unknown"),
    ]).map((e) => e.target.device.name);
    expect(sorted).toEqual(["Mine", "Session", "Free", "Busy", "New", "Offline"]);
  });
});

describe("receiver page", () => {
  it("offers Play here when the receiver is free", () => {
    const r = page(entry("Kitchen", "available"));
    fireEvent.click(screen.getByRole("button", { name: "Play here" }));
    expect(r.choose).toHaveBeenCalled();
  });

  it("offers Join when a Tonearm session is playing", () => {
    page(entry("Kitchen", "playing"));
    expect(screen.getByRole("button", { name: "Join" })).toBeTruthy();
  });

  it("asks before taking over a receiver another app is using", () => {
    const r = page(entry("Living room", "busy"));
    fireEvent.click(screen.getByRole("button", { name: "Take over" }));
    expect(r.choose).not.toHaveBeenCalled();
    expect(screen.getByText(/This stops what is playing on Living room/)).toBeTruthy();
    const dialog = document.querySelector("dialog");
    if (!dialog) throw new Error("no confirmation");
    fireEvent.click(within(dialog).getByRole("button", { name: "Take over", hidden: true }));
    expect(r.choose).toHaveBeenCalled();
  });

  it("offers Check again for an offline receiver", () => {
    page(entry("Garage", "offline"));
    expect(screen.queryByRole("button", { name: "Play here" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    expect(receivers.check).toHaveBeenCalled();
  });

  it("is a remote while connected", () => {
    const r = page(entry("Kitchen", "playing", { connected: true }));
    expect(screen.getByRole("slider", { name: "Receiver volume" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    expect(r.leave).toHaveBeenCalled();
  });
});

describe("output chooser", () => {
  it("separates this device from receivers", () => {
    const onReceivers = vi.fn();
    render(
      <OutputHub
        outputName="HD-Audio Generic"
        receiversText="2 available"
        onDevice={() => {}}
        onReceivers={onReceivers}
      />,
    );
    expect(screen.getByText("HD-Audio Generic")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Receivers/ }));
    expect(onReceivers).toHaveBeenCalled();
  });
});
