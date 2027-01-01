import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/react";
import { useRef } from "react";
import { Leaving } from "./leave";

beforeEach(() => {
  vi.useFakeTimers();
  const proto = HTMLElement.prototype;
  Object.assign(proto, { animate: vi.fn(), popover: null, showPopover: vi.fn() });
  vi.spyOn(proto, "getBoundingClientRect").mockReturnValue(new DOMRect(10, 20, 300, 80));
});
afterEach(() => {
  cleanup();
  for (const name of ["animate", "popover", "showPopover"])
    Reflect.deleteProperty(HTMLElement.prototype, name);
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function Notice({ dismissed }: { dismissed?: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  return (
    <Leaving of={ref}>
      <div ref={ref} id="notice" role="status" data-dismissed={dismissed || undefined}>
        Saved
      </div>
    </Leaving>
  );
}
const leaving = () => document.querySelector<HTMLElement>("[data-leaving]");

it("lets a removed notice fade where it was, out of reach, and then clears it", async () => {
  const view = render(<Notice />);
  view.rerender(<></>);
  await vi.advanceTimersByTimeAsync(0);
  const copy = leaving();
  expect(copy?.textContent).toBe("Saved");
  expect(copy?.style.left).toBe("10px");
  // Neither found by id nor announced a second time.
  expect(copy?.id).toBe("");
  expect(copy?.hasAttribute("role")).toBe(false);
  expect(copy?.inert).toBe(true);
  await vi.advanceTimersByTimeAsync(600);
  expect(leaving()).toBeNull();
});

it("removes at once what a finger moved away, and with reduced motion", async () => {
  render(<Notice dismissed />).rerender(<></>);
  await vi.advanceTimersByTimeAsync(0);
  expect(leaving()).toBeNull();
  vi.stubGlobal("matchMedia", () => ({ matches: true }));
  render(<Notice />).rerender(<></>);
  await vi.advanceTimersByTimeAsync(0);
  expect(leaving()).toBeNull();
});

it("leaves once when the browser closes a dialog before React does", async () => {
  function Sheet() {
    const ref = useRef<HTMLDialogElement>(null);
    return (
      <Leaving of={ref}>
        <dialog ref={ref} open>
          Queue
        </dialog>
      </Leaving>
    );
  }
  const view = render(<Sheet />);
  const dialog = view.container.querySelector("dialog");
  dialog?.dispatchEvent(Object.assign(new Event("beforetoggle"), { newState: "closed" }));
  dialog?.removeAttribute("open");
  view.rerender(<></>);
  await vi.advanceTimersByTimeAsync(20);
  expect(document.querySelectorAll("[data-leaving]")).toHaveLength(1);
});
