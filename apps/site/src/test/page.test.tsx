import { describe, expect, it } from "vitest";
import { render } from "../entry-server";

const html = render();
const page = new DOMParser().parseFromString(`<body>${html}</body>`, "text/html");

describe("the pre-rendered page", () => {
  it("has one title and the sections in order", () => {
    expect(page.querySelectorAll("h1")).toHaveLength(1);
    expect([...page.querySelectorAll(".site-section__intro h2")].map((h) => h.textContent)).toEqual(
      [
        "Bit-perfect, and it shows",
        "Your library, everywhere",
        "Play to anything",
        "How it fits together",
        "Get Tonearm",
      ],
    );
  });

  it("names every icon-only button", () => {
    for (const button of page.querySelectorAll("button")) {
      const name = button.getAttribute("aria-label") ?? button.textContent?.trim();
      expect(name, button.outerHTML.slice(0, 120)).toBeTruthy();
    }
  });

  it("loads nothing from other sites", () => {
    const allowed = /^(data:|#|\/|\.\/|https:\/\/github\.com\/Azazel55605\/tonearm(\/|$))/;
    for (const el of page.querySelectorAll("[src], [href]")) {
      const url = el.getAttribute("src") ?? el.getAttribute("href") ?? "";
      expect(url, el.outerHTML.slice(0, 120)).toMatch(allowed);
    }
  });

  it("links the main action to the getting started section", () => {
    const action = page.querySelector('a[data-variant="primary"]');
    expect(action?.getAttribute("href")).toBe("#get-it");
    expect(page.querySelector("section#get-it")).toBeTruthy();
  });
});
