import { afterEach, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), convertFileSrc: (p: string) => p }));

const { flyToPlayer, watchPresses } = await import("./flyToPlayer");
const { watchUnderGlass } = await import("./underGlass");
type Track = NonNullable<Parameters<typeof flyToPlayer>[0]>;

const track = { artworkId: 3 } as unknown as Track;
const flying = () => document.querySelectorAll(".app-flying");
let stop = () => {};
afterEach(() => {
  stop();
  document.body.innerHTML = "";
  vi.unstubAllGlobals();
});

/** A player whose cover is on screen, and animations that end when told to. */
function setUp() {
  document.body.innerHTML =
    '<div class="ta-player-bar__art"><span class="ta-artwork"></span></div>';
  const flights: { onfinish?: () => void }[] = [];
  Element.prototype.animate = vi.fn(() => {
    const flight = {};
    flights.push(flight);
    return flight as Animation;
  });
  Element.prototype.getClientRects = () => [{}] as unknown as DOMRectList;
  stop = watchPresses();
  return flights;
}

it("flies a cover to the player after a press, and clears it away", () => {
  const flights = setUp();
  window.dispatchEvent(new Event("pointerdown"));
  flyToPlayer(track);
  expect(flying()).toHaveLength(1);
  flights[0]?.onfinish?.();
  expect(flying()).toHaveLength(0);
});

it("stays put when nobody pressed anything, and with reduced motion", () => {
  setUp();
  flyToPlayer(track);
  expect(flying()).toHaveLength(0);
  vi.stubGlobal("matchMedia", () => ({ matches: true }));
  window.dispatchEvent(new Event("pointerdown"));
  flyToPlayer(track);
  expect(flying()).toHaveLength(0);
});

it("lights the floating player only while a page passes beneath it", () => {
  document.body.innerHTML = '<main class="app-mobile__content"><div></div></main>';
  const page = document.querySelector("main > div") as HTMLElement;
  Object.defineProperties(page, { scrollHeight: { value: 900 }, clientHeight: { value: 400 } });
  stop = watchUnderGlass();
  const scroll = (top: number) => {
    page.scrollTop = top;
    page.dispatchEvent(new Event("scroll"));
    return "underGlass" in document.documentElement.dataset;
  };
  expect([scroll(200), scroll(500), scroll(200), scroll(0)]).toEqual([true, false, true, false]);
});
