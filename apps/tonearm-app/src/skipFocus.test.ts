import { afterEach, describe, expect, it } from "vitest";
import { skipFocus } from "./skipFocus";

afterEach(() => {
  document.body.innerHTML = "";
});

describe("skipFocus", () => {
  const page = () => {
    document.body.innerHTML = `
      <button id="before">Close now playing</button>
      <section id="covered"><button id="inside">Album</button></section>
      <button id="after">Play</button>`;
    const el = (id: string) => document.getElementById(id) as HTMLElement;
    return { el, covered: el("covered") };
  };

  it("moves focus past the covered element in the direction of travel", () => {
    const { el, covered } = page();
    el("inside").focus();
    skipFocus(covered, { relatedTarget: el("before") });
    expect(document.activeElement).toBe(el("after"));
    el("inside").focus();
    skipFocus(covered, { relatedTarget: el("after") });
    expect(document.activeElement).toBe(el("before"));
  });

  it("skips controls that are hidden too", () => {
    const { el, covered } = page();
    el("after").setAttribute("aria-hidden", "true");
    el("inside").focus();
    skipFocus(covered, { relatedTarget: null });
    expect(document.activeElement).not.toBe(el("inside"));
  });
});
