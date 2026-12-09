import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/react";
import { useRef } from "react";
import { useCoverTilt, type TiltMode } from "../tilt";

function View({ mode }: { mode: TiltMode }) {
  const ref = useRef<HTMLDivElement>(null);
  useCoverTilt(ref, mode);
  return (
    <div ref={ref} data-testid="view">
      <span className="ta-tilt" />
    </div>
  );
}

function box(el: Element, left: number, top: number, size: number) {
  vi.spyOn(el, "getBoundingClientRect").mockReturnValue({
    left,
    top,
    width: size,
    height: size,
    right: left + size,
    bottom: top + size,
    x: left,
    y: top,
    toJSON: () => ({}),
  });
}

function pointer(el: Element, type: string, x: number, y: number, pointerType = "mouse") {
  const e = new MouseEvent(type, { clientX: x, clientY: y, bubbles: true });
  Object.defineProperty(e, "pointerType", { value: pointerType });
  el.dispatchEvent(e);
}

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("cover tilt", () => {
  it("leans toward the pointer and settles when it leaves", () => {
    let queued: FrameRequestCallback[] = [];
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => queued.push(cb));
    const flush = () => {
      const run = queued;
      queued = [];
      run.forEach((cb) => cb(0));
    };
    const { getByTestId } = render(<View mode="pointer" />);
    const view = getByTestId("view");
    box(view, 0, 0, 1000);
    const cover = view.querySelector(".ta-tilt");
    if (!cover) throw new Error("no cover");
    box(cover, 250, 250, 500);

    // The right edge of the view: full tilt to the right, no vertical tilt.
    pointer(view, "pointermove", 1000, 500);
    flush();
    expect(view.style.getPropertyValue("--ta-tilt-y")).toBe("9.00deg");
    expect(view.style.getPropertyValue("--ta-tilt-x")).toBe("0.00deg");
    expect(view.dataset.tilting).toBe("");

    // Touch doesn't tilt; leaving resets.
    pointer(view, "pointermove", 500, 0, "touch");
    flush();
    expect(view.style.getPropertyValue("--ta-tilt-y")).toBe("9.00deg");
    pointer(view, "pointerleave", 0, 0);
    flush();
    expect(view.style.getPropertyValue("--ta-tilt-y")).toBe("0.00deg");
    expect(view.dataset.tilting).toBeUndefined();
  });

  it("does nothing when off", () => {
    const { getByTestId } = render(<View mode="off" />);
    const view = getByTestId("view");
    pointer(view, "pointermove", 10, 10);
    expect(view.style.getPropertyValue("--ta-tilt-y")).toBe("");
  });
});
