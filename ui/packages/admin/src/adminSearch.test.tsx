import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { App } from "./App";
import { PLACES, findPlaces } from "./adminSearch";
import { PAGE_IDS } from "./usePage";

const sources = {
  ...import.meta.glob<string>("./pages/*.tsx", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob<string>("../../design/src/components/*Settings.tsx", {
    query: "?raw",
    import: "default",
    eager: true,
  }),
};
const pages = PAGE_IDS.map((id) => ({ id, label: id }));
const labels = (query: string) => findPlaces(query, pages).map((p) => p.label);

describe("findPlaces", () => {
  it("names only things the pages really show", () => {
    const all = Object.values(sources).join("\n");
    expect(Object.keys(sources).length).toBeGreaterThan(15);
    for (const { label, card } of PLACES) {
      expect(all, label).toContain(label);
      if (card) expect(all, card).toContain(card);
    }
  });

  it("puts names before descriptions and needs every word", () => {
    expect(labels("backup")).toEqual(["Backups"]);
    expect(labels("folders")[0]).toBe("Folders");
    expect(labels("library folders")[0]).toBe("Library folders");
    expect(labels("restore")).toEqual(["Backups"]);
    expect(labels("password")).toEqual(["Add user"]);
    expect(labels("zzz")).toEqual([]);
    expect(labels("  ")).toEqual([]);
  });

  it("knows other names when the words themselves find nothing", () => {
    expect(labels("login")).toContain("Add user");
  });
});

describe("the search in the sidebar", () => {
  beforeEach(() => {
    location.hash = "";
    Element.prototype.scrollIntoView = () => undefined;
    vi.stubGlobal("matchMedia", (media: string) =>
      Object.assign(new EventTarget(), { media, matches: false }),
    );
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL) => {
        const { pathname } = new URL(String(input), "http://localhost");
        const body = pathname.endsWith("/setup")
          ? { needed: false }
          : pathname.endsWith("/me")
            ? { id: 1, username: "admin", role: "admin", createdAt: 0, scopes: ["admin"] }
            : null;
        return Promise.resolve(
          body
            ? new Response(JSON.stringify(body))
            : new Response(JSON.stringify({ error: { code: "x", message: "No" } }), {
                status: 404,
              }),
        );
      }),
    );
  });
  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
  });

  it("opens the page and marks what was found", async () => {
    render(<App />);
    const search = await screen.findByRole("searchbox", { name: "Search the admin" });
    fireEvent.change(search, { target: { value: "theme" } });
    expect(screen.queryByRole("button", { name: "Providers" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Theme and surfaces/ }));
    await waitFor(() => expect(location.hash).toBe("#/settings"));
    await waitFor(() =>
      expect(document.querySelector("[data-found]")?.textContent).toContain("Theme and surfaces"),
    );
    // The page list is back.
    expect(screen.getByRole("button", { name: "Providers" })).toBeTruthy();
  });

  it("opens the first result on Enter, also inside a library view", async () => {
    render(<App />);
    const search = await screen.findByRole("searchbox", { name: "Search the admin" });
    fireEvent.change(search, { target: { value: "duplicates" } });
    fireEvent.submit(search);
    const tab = await screen.findByRole("tab", { name: "Editions" });
    await waitFor(() => expect(tab.getAttribute("aria-selected")).toBe("true"));
  });

  it("says when nothing matches", async () => {
    render(<App />);
    const search = await screen.findByRole("searchbox", { name: "Search the admin" });
    fireEvent.change(search, { target: { value: "zzz" } });
    expect(screen.getByText("Nothing matches “zzz”.")).toBeTruthy();
  });
});
