import { describe, expect, it } from "vitest";
import { pages, render } from "../entry-server";

const parse = (url: string) =>
  new DOMParser().parseFromString(`<body>${render(url)}</body>`, "text/html");
const home = parse("/");

describe("every pre-rendered page", () => {
  for (const meta of pages) {
    const page = parse(meta.path);

    it(`${meta.path} has one h1 and the footer`, () => {
      expect(page.querySelectorAll("h1")).toHaveLength(1);
      expect(page.querySelector('.site-footer a[href="/privacy"]')).toBeTruthy();
    });

    it(`${meta.path} names every button`, () => {
      for (const button of page.querySelectorAll("button")) {
        const name = button.getAttribute("aria-label") ?? button.textContent?.trim();
        expect(name, button.outerHTML.slice(0, 120)).toBeTruthy();
      }
    });

    it(`${meta.path} loads nothing from other sites`, () => {
      // A single "/" is a same-site path; "//host" is another site, so it must not pass.
      const sameSite = /^(data:|#|\/(?!\/)|\.\/)/;
      expect("//cdn.example/x.js").not.toMatch(sameSite);
      expect("https://cdn.example/x.js").not.toMatch(sameSite);
      for (const el of page.querySelectorAll("[src], link[href]")) {
        const url = el.getAttribute("src") ?? el.getAttribute("href") ?? "";
        expect(url, el.outerHTML.slice(0, 120)).toMatch(sameSite);
      }
      for (const a of page.querySelectorAll("a[href]")) {
        const url = a.getAttribute("href") ?? "";
        expect(url, a.outerHTML.slice(0, 120)).toMatch(/^(#|\/(?!\/)|https:\/\/)/);
      }
    });
  }
});

describe("the home page", () => {
  it("has the sections in order", () => {
    expect([...home.querySelectorAll(".site-section__intro h2")].map((h) => h.textContent)).toEqual(
      [
        "Bit-perfect, and it shows",
        "Your library, everywhere",
        "Play to anything",
        "More than a play button",
        "How it fits together",
        "Get Tonearm",
      ],
    );
  });

  it("links the main action to the getting started section", () => {
    const actions = home.querySelectorAll('a[data-variant="primary"]');
    expect(actions).toHaveLength(1);
    expect(actions[0]?.getAttribute("href")).toBe("#get-it");
    expect(home.querySelector("section#get-it")).toBeTruthy();
  });
});

describe("routing", () => {
  it("renders a not-found page for unknown paths", () => {
    const page = parse("/nope");
    expect(page.querySelector("h1")?.textContent).toBe("Page not found");
    expect(page.querySelector('main a[href="/"]')).toBeTruthy();
  });

  it("matches paths case-sensitively, as Cloudflare does", () => {
    expect(parse("/Privacy").querySelector("h1")?.textContent).toBe("Page not found");
  });

  it("lists a file and head text for every page", () => {
    for (const meta of pages) {
      expect(meta.file).toMatch(/\.html$/);
      expect(meta.title).toContain("Tonearm");
      expect(meta.description.length).toBeGreaterThan(20);
    }
  });
});

describe("the privacy page", () => {
  const page = parse("/privacy");

  it("is pre-rendered to its own file", () => {
    expect(pages.find((p) => p.path === "/privacy")?.file).toBe("privacy.html");
  });

  it("explains external sharing, lookup data and subscription privacy", () => {
    const text = page.body.textContent?.replace(/\s+/g, " ");
    expect(text).toContain("ListenBrainz sharing is off by default");
    expect(text).toContain("separate choice on that device");
    expect(text).toContain("Pending listens can still upload");
    expect(text).toContain("Discord Rich Presence");
    expect(text).toContain("AcoustID receives an existing track ID or an audio fingerprint");
    expect(text).toContain("Discogs receives the album title and artist");
    expect(text).toContain("private subscription link can contain an access token");
  });

  it("says what is and isn't collected, and where to ask", () => {
    expect(page.querySelector("h1")?.textContent).toBe("Privacy");
    expect([...page.querySelectorAll("h2")].map((h) => h.textContent)).toEqual([
      "In short",
      "This website",
      "The apps and the server",
      "Sharing what you play",
      "Looking up music",
      "Weather and the music map",
      "Music cards",
      "GitHub",
      "Questions",
    ]);
    expect(page.body.textContent).toContain("Cloudflare");
    expect(page.body.textContent).toContain("discards the camera frames");
    expect(page.body.textContent).toContain("Weather is off by default");
    expect(page.body.textContent).toContain("Open-Meteo");
    expect(
      page.querySelector('a[href="https://github.com/Azazel55605/tonearm/issues"]'),
    ).toBeTruthy();
    expect(page.querySelector('main a[href="/"]')).toBeTruthy();
  });
});
