import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { People } from "./People";

const artistId = "11111111-1234-4567-89ab-0123456789ab";
const candidate = {
  id: artistId,
  name: "Tove Lind",
  type: "Person",
  country: "NO",
  area: "Bergen",
  disambiguation: "cellist",
  begin: "1970",
  end: null,
  sourceUrl: `https://musicbrainz.org/artist/${artistId}`,
};
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function serve(enabled: boolean) {
  const lists: URLSearchParams[] = [];
  const decisions: unknown[] = [];
  const person = { id: "p1", name: "Tove", musicBrainzId: null, status: "review" };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init: RequestInit) => {
      if (path.startsWith("/api/v1/library/people?")) {
        lists.push(new URLSearchParams(path.split("?")[1]));
        return Response.json({ items: [{ ...person, trackCount: 3 }], total: 1 });
      }
      expect(path).toBe("/api/v1/people/p1/match");
      const match = { ...person, enabled, profile: null, candidates: [candidate], updatedAt: 1 };
      if (init.method !== "PUT") return Response.json(match);
      decisions.push(JSON.parse(String(init.body)));
      return Response.json({ ...match, status: "selected", profile: candidate, candidates: [] });
    }),
  );
  return { lists, decisions };
}

it("searches, filters and waits for someone to confirm a match", async () => {
  const { lists, decisions } = serve(true);
  render(<People />);
  await screen.findByText(/3 tracks · Needs review/);
  fireEvent.change(screen.getByLabelText("Search people"), { target: { value: " tove " } });
  await waitFor(() => expect(lists.at(-1)?.get("q")).toBe("tove"));
  fireEvent.click(screen.getByLabelText("Needs review"));
  await waitFor(() => expect(lists.at(-1)?.get("review")).toBe("true"));
  fireEvent.click(await screen.findByRole("button", { name: "Review Tove" }));
  await screen.findByText("cellist · Person · Bergen · since 1970");
  expect(decisions).toEqual([]);
  const before = lists.length;
  fireEvent.click(screen.getByText("Use this person"));
  await screen.findByText(/You confirmed this profile/);
  expect(decisions).toEqual([{ action: "select", artistId }]);
  await waitFor(() => expect(lists.length).toBeGreaterThan(before));
});

it("takes a pasted artist link", async () => {
  const { decisions } = serve(true);
  render(<People />);
  fireEvent.click(await screen.findByRole("button", { name: "Review Tove" }));
  const field = await screen.findByLabelText("MusicBrainz artist ID or link");
  fireEvent.change(field, { target: { value: "nonsense" } });
  expect(screen.getByText<HTMLButtonElement>("Use this ID").closest("button")?.disabled).toBe(true);
  fireEvent.change(field, { target: { value: candidate.sourceUrl } });
  fireEvent.click(screen.getByText("Use this ID"));
  await waitFor(() => expect(decisions).toEqual([{ action: "select", artistId }]));
});

it("still allows tags only and removing a decision with MusicBrainz off", async () => {
  const { decisions } = serve(false);
  render(<People />);
  fireEvent.click(await screen.findByRole("button", { name: "Review Tove" }));
  const button = async (name: string) => (await screen.findByText(name)).closest("button");
  expect((await button("Search MusicBrainz"))?.disabled).toBe(true);
  expect((await button("Use this person"))?.disabled).toBe(true);
  expect((await button("Remove the decision"))?.disabled).toBe(false);
  fireEvent.click(screen.getByText("Use tags only"));
  await waitFor(() => expect(decisions).toEqual([{ action: "ignore" }]));
});
