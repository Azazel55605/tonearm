import { afterEach, expect, it } from "vitest";
import { installAppInteractions } from "./appInteractions";

let remove: (() => void) | undefined;
afterEach(() => remove?.());

it("blocks browser reload, zoom, context menus and pinch gestures", () => {
  remove = installAppInteractions();
  const keyboard = (key: string, extra?: KeyboardEventInit) =>
    new KeyboardEvent("keydown", { key, cancelable: true, ...extra });
  for (const event of [
    keyboard("F5"),
    keyboard("R", { ctrlKey: true, shiftKey: true }),
    keyboard("-", { metaKey: true }),
    keyboard("+", { ctrlKey: true, code: "NumpadAdd" }),
    new WheelEvent("wheel", { ctrlKey: true, cancelable: true }),
    new Event("contextmenu", { cancelable: true }),
    new Event("gesturestart", { cancelable: true }),
  ]) {
    expect(window.dispatchEvent(event)).toBe(false);
  }
  remove();
  expect(window.dispatchEvent(keyboard("F5"))).toBe(true);
});

it("allows text editing, normal scrolling and app controls", () => {
  remove = installAppInteractions();
  for (const key of ["a", "c", "v", "x", "z"]) {
    expect(
      window.dispatchEvent(new KeyboardEvent("keydown", { key, ctrlKey: true, cancelable: true })),
    ).toBe(true);
  }
  expect(window.dispatchEvent(new KeyboardEvent("keydown", { key: "r", cancelable: true }))).toBe(
    true,
  );
  expect(window.dispatchEvent(new WheelEvent("wheel", { deltaY: 40, cancelable: true }))).toBe(
    true,
  );
});
