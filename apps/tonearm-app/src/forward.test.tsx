import { act, cleanup, fireEvent, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { useState } from "react";
import { useForward, watchSideButtons } from "./forward";

afterEach(cleanup);

it("goes forward to what Back left, until you go somewhere else", () => {
  const { result } = renderHook(() => {
    const [at, setAt] = useState("library");
    const nav = useForward({ at }, (p) => setAt(p.at));
    return {
      at,
      open: setAt,
      back: (to: string) => {
        nav.leaving();
        setAt(to);
      },
      forward: nav.forward,
    };
  });
  const at = (change: () => void) => {
    act(change);
    return result.current.at;
  };
  at(() => result.current.open("artist"));
  at(() => result.current.open("album"));
  at(() => result.current.back("artist"));
  at(() => result.current.back("library"));
  expect(at(() => result.current.forward())).toBe("artist");
  expect(at(() => result.current.forward())).toBe("album");
  expect(at(() => result.current.forward())).toBe("album");
  at(() => result.current.back("artist"));
  at(() => result.current.open("playlist"));
  expect(at(() => result.current.forward())).toBe("playlist");
});

it("uses the mouse's side buttons and keeps the web view's history out of it", () => {
  const back = vi.fn();
  const forward = vi.fn();
  const stop = watchSideButtons(back, forward);
  expect(fireEvent.mouseUp(document.body, { button: 3 })).toBe(false);
  expect(fireEvent.mouseUp(document.body, { button: 4 })).toBe(false);
  expect(fireEvent.mouseUp(document.body, { button: 0 })).toBe(true);
  expect([back.mock.calls.length, forward.mock.calls.length]).toEqual([1, 1]);
  stop();
  fireEvent.mouseUp(document.body, { button: 3 });
  expect(back).toHaveBeenCalledTimes(1);
});
