import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { SelectField, Slider } from "@tonearm/design";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { dismissTvPopup, installTvRemote, tvPopupOpen, tvTextField } from "./tvRemote";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (path: string) => path,
}));
const { Connect } = await import("./screens");

let dispose: () => void;
const cursor = () => document.querySelector("[data-tv-focus]");
function press(key: Parameters<NonNullable<Window["__tonearmTVKey"]>>[0]) {
  let keyboard = false;
  act(() => {
    if (!window.__tonearmTVKey) throw new Error("TV remote is not installed");
    keyboard = window.__tonearmTVKey(key);
  });
  return keyboard;
}

beforeEach(() => {
  window.__tonearmTV = true;
  HTMLElement.prototype.scrollIntoView = vi.fn();
  // jsdom has no layout. Stack the form vertically and give the grid
  // and sidebar buttons their own screen coordinates.
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
    this: HTMLElement,
  ) {
    const row = [...document.querySelectorAll("button,input,.ta-check")].indexOf(this);
    return new DOMRect(Number(this.dataset.x ?? 0), Number(this.dataset.y ?? row * 60), 100, 40);
  });
});
afterEach(() => {
  dispose();
  delete window.__tonearmTV;
  delete window.__tonearmTVInput;
  Reflect.deleteProperty(HTMLElement.prototype, "scrollIntoView");
  cleanup();
  vi.restoreAllMocks();
  invoke.mockReset();
});

describe("TV remote", () => {
  it("uses explicit neighbours without measuring the other tiles and skips missing targets", () => {
    render(
      <>
        <button data-x="0" data-y="0">
          Away
        </button>
        <button data-tv-default data-tv-right="chosen" data-y="80">
          Here
        </button>
        <button data-x="120" data-y="80">
          Nearest
        </button>
        <button id="chosen" data-x="240" data-y="80" data-tv-left="gone">
          Chosen
        </button>
      </>,
    );
    dispose = installTvRemote();
    expect(cursor()?.textContent).toBe("Here");
    const away = vi.fn(() => new DOMRect(0, 0, 100, 40));
    screen.getByText("Away").getBoundingClientRect = away;
    press("ArrowRight");
    expect(cursor()?.textContent).toBe("Chosen");
    expect(away).not.toHaveBeenCalled();
    press("ArrowLeft");
    expect(cursor()?.textContent).toBe("Nearest");
  });

  it("opens native search without moving focus into Chromium", () => {
    const native: NonNullable<Window["__tonearmTVInput"]> = {
      postMessage: vi.fn(),
      onmessage: null,
    };
    window.__tonearmTVInput = native;
    const commit = vi.fn();
    render(<input value="Artist" {...tvTextField("search", "Artist", commit)} />);
    dispose = installTvRemote();
    expect(press("Enter")).toBe(false);
    expect(native.postMessage).toHaveBeenCalledWith(
      JSON.stringify({ field: "search", value: "Artist" }),
    );
    native.onmessage?.(new MessageEvent("message", { data: JSON.stringify("Björk") }));
    expect(commit).toHaveBeenCalledWith("Björk");
  });

  it("uses a separate native editor for each login field and preserves cancelled edits", async () => {
    const native: NonNullable<Window["__tonearmTVInput"]> = {
      postMessage: vi.fn(),
      onmessage: null,
    };
    window.__tonearmTVInput = native;
    const connected = vi.fn();
    invoke.mockResolvedValue({ username: "test" });
    render(<Connect onConnected={connected} />);
    dispose = installTvRemote();
    const edit = (field: string, value: string, reply: string | null) => {
      const before = cursor();
      expect(press("Enter")).toBe(false); // No WebView keyboard request.
      expect(document.activeElement).not.toBe(before);
      expect(native.postMessage).toHaveBeenLastCalledWith(JSON.stringify({ field, value }));
      // Repeated OK must not open another dialog.
      const count = vi.mocked(native.postMessage).mock.calls.length;
      press("Enter");
      expect(native.postMessage).toHaveBeenCalledTimes(count);
      act(() => {
        native.onmessage?.(new MessageEvent("message", { data: JSON.stringify(reply) }));
      });
      expect(native.onmessage).toBeNull();
      expect(cursor()).toBe(before);
    };
    edit("address", "", "nas.local:8350");
    press("ArrowDown");
    edit("username", "", "first");
    press("ArrowDown");
    const password = 'mü "sic" \\ ☀';
    edit("password", "", password);
    edit("password", password, null);
    press("ArrowUp");
    edit("username", "first", "");
    const submit = screen.getByRole<HTMLButtonElement>("button", { name: "Connect" });
    expect(submit.disabled).toBe(true);
    edit("username", "", "test");
    expect(submit.disabled).toBe(false);
    for (let i = 0; i < 3; i++) press("ArrowDown");
    expect(cursor()).toBe(submit);
    press("Enter");
    await vi.waitFor(() => expect(connected).toHaveBeenCalledOnce());
    expect(invoke).toHaveBeenCalledExactlyOnceWith("server_connect", {
      url: "nas.local:8350",
      username: "test",
      password,
      checkCertificate: true,
    });
  });

  it("only requests the keyboard on OK, then connects once with the selected options", async () => {
    const onConnected = vi.fn();
    invoke.mockResolvedValue({ username: "lena" });
    render(<Connect onConnected={onConnected} onWithoutServer={vi.fn()} />);
    dispose = installTvRemote();
    for (const [label, value] of [
      ["Server address", "nas.local:8350"],
      ["Username", "lena"],
      ["Password", "listen closely"],
    ] as const) {
      const field = screen.getByLabelText(label);
      expect(cursor()).toBe(field);
      expect(document.activeElement).not.toBe(field);
      expect(press("Enter")).toBe(true);
      expect(document.activeElement).toBe(field);
      fireEvent.change(field, { target: { value } });
      expect(press("ArrowDown")).toBe(false);
    }
    expect(cursor()).toBe(screen.getByRole("checkbox").closest("label"));
    expect(press("Enter")).toBe(false);
    press("ArrowDown");
    expect(cursor()).toBe(screen.getByRole("button", { name: "Connect" }));
    press("Enter");
    await vi.waitFor(() => expect(onConnected).toHaveBeenCalledOnce());
    expect(invoke).toHaveBeenCalledExactlyOnceWith("server_connect", {
      url: "nas.local:8350",
      username: "lena",
      password: "listen closely",
      checkCertificate: false,
    });
  });

  it("skips disabled Connect and can open the device library with no credentials", () => {
    const offline = vi.fn();
    render(<Connect onConnected={vi.fn()} onWithoutServer={offline} />);
    dispose = installTvRemote();
    for (let i = 0; i < 4; i++) press("ArrowDown");
    expect(cursor()).toBe(screen.getByRole("button", { name: "Use without a server" }));
    press("Enter");
    expect(offline).toHaveBeenCalledOnce();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("keeps an editor in view when the keyboard shrinks the viewport", () => {
    delete window.__tonearmTV; // Older WebViews activate on the first key.
    render(<Connect onConnected={vi.fn()} />);
    dispose = installTvRemote();
    expect(press("Enter")).toBe(true);
    const address = screen.getByLabelText("Server address");
    address.scrollIntoView = vi.fn();
    fireEvent(window, new Event("resize"));
    expect(address.scrollIntoView).toHaveBeenCalledWith(
      expect.objectContaining({ block: "center" }),
    );
    expect(cursor()).toBe(document.activeElement);
  });

  it("uses Left and Right for a slider, then moves away with Up or Down", () => {
    const change = vi.fn();
    render(
      <>
        <Slider label="Seek" value={50} max={100} onChange={change} />
        <button>Next row</button>
      </>,
    );
    dispose = installTvRemote();
    press("ArrowRight");
    expect(change).toHaveBeenCalledWith(51);
    press("ArrowLeft");
    expect(change).toHaveBeenCalledWith(49);
    press("ArrowDown");
    expect(cursor()?.textContent).toBe("Next row");
    press("ArrowUp");
    expect(cursor()).toBe(screen.getByRole("slider"));
  });

  it("enters an album, keeps Down in its pane and returns to the selected cover", async () => {
    const play = vi.fn();
    const library = (detail: boolean) => (
      <>
        <button className="ta-nav-item" aria-current="page" data-y="60">
          Library
        </button>
        <div className="app-scroll app-scroll--library" hidden={detail}>
          <button data-x="140" data-y="60">
            First
          </button>
          <button data-x="260" data-y="60">
            Second
          </button>
        </div>
        {detail && (
          <div className="app-scroll">
            <button className="app-back" data-x="140" data-y="0">
              Back
            </button>
            <button onClick={play} data-x="360" data-y="250">
              Play album
            </button>
          </div>
        )}
      </>
    );
    const page = render(library(false));
    dispose = installTvRemote();
    press("ArrowRight");
    press("ArrowRight");
    expect(cursor()?.textContent).toBe("Second");
    page.rerender(library(true));
    await vi.waitFor(() => expect(cursor()?.textContent).toBe("Back"));
    press("ArrowDown");
    press("Enter");
    expect(play).toHaveBeenCalledOnce();
    page.rerender(library(false));
    await vi.waitFor(() => expect(cursor()?.textContent).toBe("Second"));
  });

  it("keeps a popup's keys inside it and dismisses a picker before its dialog", () => {
    const changed = vi.fn();
    render(
      <>
        <button>Underlying screen</button>
        <dialog open>
          <SelectField
            label="Output"
            options={[
              { value: "a", label: "One" },
              { value: "b", label: "Two" },
            ]}
            onChange={changed}
          />
          <button>Done</button>
        </dialog>
      </>,
    );
    const dialog = screen.getByRole("dialog") as HTMLDialogElement;
    dialog.close = vi.fn(() => {
      dialog.open = false;
    });
    dispose = installTvRemote();
    press("ArrowUp");
    expect(cursor()).toBe(screen.getByRole("combobox"));
    press("Enter");
    press("ArrowDown");
    press("Enter");
    expect(changed).toHaveBeenCalledWith({ target: { value: "b" } });
    press("Enter");
    act(() => {
      expect(dismissTvPopup()).toBe(true);
    });
    expect(dialog.open).toBe(true);
    expect(cursor()?.getAttribute("aria-expanded")).toBe("false");
    expect(dismissTvPopup()).toBe(true);
    expect(tvPopupOpen()).toBe(false);
  });

  it("leaves keyboard and focus alone on phones and desktop", () => {
    delete window.__tonearmTV;
    render(<Connect onConnected={vi.fn()} />);
    dispose = installTvRemote();
    fireEvent.keyDown(document, { key: "ArrowDown" });
    expect(cursor()).toBeNull();
    expect(document.documentElement.hasAttribute("data-tv")).toBe(false);
  });
});
