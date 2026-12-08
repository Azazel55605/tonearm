import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string, scheme: string) => `${scheme}://localhost/${p}`,
}));

const { Connect, DevicesScreen } = await import("./screens");

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

function fill(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

describe("Connect", () => {
  it("signs in with what was typed", async () => {
    const info = { url: "http://nas.local:8350", username: "lena", role: "user" };
    invoke.mockResolvedValue(info);
    const onConnected = vi.fn();
    render(<Connect onConnected={onConnected} />);
    fill("Server address", "nas.local:8350");
    fill("Username", "lena");
    fill("Password", "listen closely");
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await vi.waitFor(() => expect(onConnected).toHaveBeenCalledWith(info));
    expect(invoke).toHaveBeenCalledWith("server_connect", {
      url: "nas.local:8350",
      username: "lena",
      password: "listen closely",
    });
  });

  it("shows the server's reason when sign-in fails", async () => {
    invoke.mockRejectedValue("That username and password don't match.");
    render(<Connect onConnected={() => {}} />);
    fill("Server address", "nas.local");
    fill("Username", "lena");
    fill("Password", "wrong");
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    expect((await screen.findByRole("alert")).textContent).toBe(
      "That username and password don't match.",
    );
  });
});

describe("Output device", () => {
  it("marks the device in use and switches on click", async () => {
    invoke.mockImplementation((cmd: string) =>
      Promise.resolve(
        cmd === "output_devices"
          ? {
              devices: [
                { id: "hw:CARD=DAC,DEV=0", name: "USB DAC", direct: true },
                { id: "default", name: "Default ALSA Output", direct: false },
              ],
              selected: "default",
            }
          : undefined,
      ),
    );
    render(<DevicesScreen />);
    const dac = await screen.findByRole("button", { name: /USB DAC/ });
    expect(dac.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(dac);
    await vi.waitFor(() => expect(dac.getAttribute("aria-pressed")).toBe("true"));
    expect(invoke).toHaveBeenCalledWith("output_select", { id: "hw:CARD=DAC,DEV=0" });
  });
});
