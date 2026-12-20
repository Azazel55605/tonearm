import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { LightingSettings, type GoveeLight, type LightingStatus } from "./LightingSettings";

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
  await screen.findByText("Scan for lights");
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
