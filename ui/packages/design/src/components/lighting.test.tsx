import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import {
  LightControls,
  LightingSettings,
  type GoveeLight,
  type LightingStatus,
} from "./LightingSettings";

// jsdom has no modal dialogs.
HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
};
HTMLDialogElement.prototype.close = function () {
  this.open = false;
};

afterEach(cleanup);

function setup() {
  let status: LightingStatus = { lights: [], activity: {}, error: null };
  const api = {
    get: vi.fn(async () => status),
    discover: vi.fn(async () => [{ address: "192.168.10.8", model: "H6076" }]),
    save: vi.fn(async (lights: GoveeLight[]) => {
      status = { ...status, lights };
      return status;
    }),
  };
  render(
    <LightingSettings
      api={api}
      scope="server"
      targets={[
        { value: "receiver:3", label: "Kitchen" },
        { value: "receiver:7", label: "Living room" },
      ]}
    />,
  );
  return api;
}

async function open() {
  fireEvent.click(screen.getByText("Manage lights"));
  const scan = screen.getByRole<HTMLButtonElement>("button", { name: "Scan for lights" });
  await waitFor(() => expect(scan.disabled).toBe(false));
  return scan;
}

it("only scans on request and saves a light to the selected receiver", async () => {
  const api = setup();
  const scan = await open();
  expect(api.discover).not.toHaveBeenCalled();
  fireEvent.click(scan);
  fireEvent.click(await screen.findByRole("button", { name: /Add H6076/ }));
  fireEvent.click(screen.getByRole("combobox", { name: "Follow playback on" }));
  fireEvent.click(screen.getByRole("option", { name: "Living room" }));
  fireEvent.click(screen.getByRole("radio", { name: "Reactive" }));
  fireEvent.change(screen.getByLabelText("Smoothing"), { target: { value: "82" } });
  fireEvent.change(screen.getByLabelText("Light delay"), { target: { value: "375" } });
  expect(api.save).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Save light"));
  fireEvent.click(await screen.findByRole("button", { name: "Edit H6076" }));
  expect(api.save).toHaveBeenCalledWith([
    {
      name: "H6076",
      address: "192.168.10.8",
      mode: "reactive",
      brightness: 50,
      delayMs: 375,
      smoothing: 82,
      target: "receiver:7",
    },
  ]);
  fireEvent.click(screen.getByText("Remove light"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(api.save).toHaveBeenLastCalledWith([]);
});

it("allows manual entry without a scan and preserves a draft after a failed save", async () => {
  const api = setup();
  await open();
  const address = screen.getByLabelText("Light IP address");
  fireEvent.change(address, { target: { value: "192.168.22.300" } });
  fireEvent.click(screen.getByText("Add by IP"));
  expect(screen.getByRole("alert").textContent).toContain("IPv4");
  fireEvent.change(address, { target: { value: "192.168.22.15" } });
  fireEvent.click(screen.getByText("Add by IP"));
  expect(screen.getByRole("dialog", { name: "Add light" })).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Light name"), { target: { value: "Desk" } });
  fireEvent.click(screen.getByRole("radio", { name: "Off" }));
  api.save.mockRejectedValueOnce("Check the receiver");
  fireEvent.click(screen.getByText("Save light"));
  expect((await screen.findByRole("alert")).textContent).toContain("Check the receiver");
  expect(screen.getByDisplayValue("Desk")).toBeTruthy();
  fireEvent.click(screen.getByText("Save light"));
  await screen.findByRole("button", { name: "Edit Desk" });
  expect(api.discover).not.toHaveBeenCalled();
});

it("controls only the receiver's lights and keeps changes made elsewhere", async () => {
  const light = (address: string, name: string, target: string): GoveeLight => ({
    address,
    name,
    target,
    mode: "ambient",
    brightness: 50,
    smoothing: 65,
    delayMs: 0,
  });
  let status: LightingStatus = {
    lights: [
      light("10.0.0.5", "Left lamp", "receiver:6"),
      light("10.0.0.6", "Right lamp", "receiver:6"),
      light("10.0.0.7", "Hall strip", "receiver:4"),
    ],
    activity: { "10.0.0.5": { state: "syncing", error: null } },
    error: null,
  };
  const api = {
    get: vi.fn(async () => status),
    discover: vi.fn(async () => []),
    save: vi.fn(async (lights: GoveeLight[]) => {
      status = { ...status, lights };
      return status;
    }),
  };
  render(<LightControls api={api} targets={["receiver:6"]} />);
  expect(await screen.findByText("2 lights · Following playback")).toBeTruthy();
  expect(screen.queryByText(/Hall strip/)).toBeNull();

  // Someone else renames the other receiver's light before this change is saved.
  status = {
    ...status,
    lights: [...status.lights.slice(0, 2), light("10.0.0.7", "Hall", "receiver:4")],
  };
  fireEvent.click(screen.getByRole("radio", { name: "Reactive" }));
  await waitFor(() => expect(api.save).toHaveBeenCalledTimes(1));
  expect(api.save.mock.calls[0]?.[0]).toEqual([
    { ...light("10.0.0.5", "Left lamp", "receiver:6"), mode: "reactive" },
    { ...light("10.0.0.6", "Right lamp", "receiver:6"), mode: "reactive" },
    light("10.0.0.7", "Hall", "receiver:4"),
  ]);

  vi.useFakeTimers();
  fireEvent.change(screen.getByLabelText("Light brightness"), { target: { value: "80" } });
  fireEvent.change(screen.getByLabelText("Light brightness"), { target: { value: "95" } });
  expect(api.save).toHaveBeenCalledTimes(1);
  await vi.advanceTimersByTimeAsync(400);
  vi.useRealTimers();
  await waitFor(() => expect(api.save).toHaveBeenCalledTimes(2));
  const saved = api.save.mock.calls[1]?.[0] ?? [];
  expect(saved.map((l) => [l.mode, l.brightness])).toEqual([
    ["reactive", 95],
    ["reactive", 95],
    ["ambient", 50],
  ]);

  fireEvent.change(screen.getByLabelText("Light smoothing"), { target: { value: "20" } });
  await waitFor(() => expect(api.save).toHaveBeenCalledTimes(3));
  expect(api.save.mock.calls[2]?.[0].map((l) => l.smoothing)).toEqual([20, 20, 65]);

  fireEvent.click(screen.getByRole("radio", { name: "Ambient" }));
  await waitFor(() => expect(screen.queryByLabelText("Light smoothing")).toBeNull());
  expect(screen.getByLabelText("Light brightness")).toBeTruthy();
  fireEvent.click(screen.getByRole("radio", { name: "Off" }));
  await waitFor(() => expect(screen.queryByLabelText("Light brightness")).toBeNull());
});

it("shows nothing for a receiver without lights", async () => {
  const api = {
    get: vi.fn(async (): Promise<LightingStatus> => ({ lights: [], activity: {}, error: null })),
    discover: vi.fn(async () => []),
    save: vi.fn(),
  };
  const { container } = render(<LightControls api={api} targets={["receiver:6"]} />);
  await waitFor(() => expect(api.get).toHaveBeenCalled());
  expect(container.innerHTML).toBe("");
});
