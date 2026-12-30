import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { installScrollEdges } from "./scrollEdges";

let reduced = false;
let remove: () => void;
let el: HTMLElement;
const animate = vi.fn<
  (frames: Record<string, string[]>, options: { duration: number }) => { cancel: () => void }
>(() => ({ cancel: vi.fn() }));

beforeEach(() => {
  reduced = false;
  animate.mockClear();
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query.includes("reduced-motion") ? reduced : true,
  }));
  el = document.createElement("div");
  Object.defineProperties(el, {
    scrollHeight: { value: 600 },
    clientHeight: { value: 200 },
  });
  Object.assign(el, { animate });
  document.body.append(el);
  remove = installScrollEdges();
});

afterEach(() => {
  remove();
  el.remove();
  vi.unstubAllGlobals();
});

const scrollTo = (top: number) => {
  animate.mockClear();
  el.scrollTop = top;
  el.dispatchEvent(new Event("scroll"));
  return animate.mock.calls.flatMap(([frames]) =>
    Object.keys(frames).filter((key) => key !== "--ta-scroll-tick"),
  );
};

it("animates the thumb only when it reaches or leaves an end", () => {
  expect(scrollTo(200)).toEqual(["--ta-scroll-start"]);
  expect(scrollTo(300)).toEqual([]);
  expect(scrollTo(400)).toEqual(["--ta-scroll-end", "--ta-scroll-press-end"]);
  expect(scrollTo(400)).toEqual([]);
  expect(scrollTo(0)).toEqual(["--ta-scroll-start", "--ta-scroll-press-start", "--ta-scroll-end"]);
});

it("doesn't squash or animate with reduced motion", () => {
  reduced = true;
  scrollTo(200);
  expect(scrollTo(400)).toEqual(["--ta-scroll-end"]);
  expect(animate.mock.calls[0]?.[1].duration).toBe(0);
});
