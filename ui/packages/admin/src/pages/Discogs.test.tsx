import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { DiscogsRelease, IntegrationStatus } from "@tonearm/design";
import { api } from "../api";
import { DiscogsCard, DiscogsMatch } from "./Discogs";

HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
};
HTMLDialogElement.prototype.close = function () {
  this.open = false;
};

const status = (linked: boolean, canManage = true): IntegrationStatus => ({
  listenBrainz: { linked: false, sharing: false, pending: 0, generation: null },
  podcasts: { enabled: false, feeds: [] },
  discogs: { linked, canManage },
});
const release = (id: number, title = "Night Signals"): DiscogsRelease => ({
  id,
  url: `https://www.discogs.com/release/${id}`,
  title,
  year: 1994,
  country: "UK",
  released: null,
  artists: [],
  credits: [],
  genres: [],
  styles: [],
  labels: [{ name: "Harbour Records", catalogueNumber: "HR 7" }],
  formats: [],
  tracks: [{ title: "Lantern", position: "A1", duration: null, artists: [], credits: [] }],
});

beforeEach(() => {
  vi.spyOn(api.integrations, "status").mockResolvedValue(status(true));
  vi.spyOn(api.integrations, "discogsRelease").mockResolvedValue({ release: null });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

async function openPanel() {
  // Opening details already queues a toggle in jsdom. A second synthetic
  // toggle can disable Search again just as the test presses it.
  fireEvent.click(await screen.findByText("Discogs edition"));
  await screen.findByText(/Not matched/);
  expect(api.integrations.discogsRelease).toHaveBeenCalledTimes(1);
}

it("connects with a masked token and warns before removing every match", async () => {
  vi.mocked(api.integrations.status).mockResolvedValue(status(false));
  const link = vi.spyOn(api.integrations, "discogsLink").mockResolvedValue({ linked: true });
  const unlink = vi.spyOn(api.integrations, "discogsUnlink").mockResolvedValue({ linked: false });
  render(<DiscogsCard />);
  fireEvent.click(await screen.findByRole("button", { name: "Connect Discogs" }));
  const token = screen.getByLabelText<HTMLInputElement>("Personal access token");
  expect(token.type).toBe("password");
  fireEvent.change(token, { target: { value: "private-token" } });
  fireEvent.submit(token.closest("form") as HTMLFormElement);
  expect(token.value).toBe("");
  expect(link).toHaveBeenCalledWith("private-token");
  fireEvent.click(await screen.findByRole("button", { name: "Disconnect Discogs" }));
  screen.getByText(/every album match on this server/);
  expect(unlink).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
  await screen.findByText("Not connected");
});

it("is hidden from people who can't manage it and on older servers", async () => {
  vi.mocked(api.integrations.status).mockResolvedValueOnce(status(true, false));
  const first = render(<DiscogsCard />);
  await waitFor(() => expect(api.integrations.status).toHaveBeenCalled());
  await Promise.resolve();
  expect(first.container.textContent).toBe("");
  vi.mocked(api.integrations.status).mockRejectedValue(new Error("Not found"));
  const second = render(<DiscogsMatch albumId={1} title="Night Signals" />);
  await Promise.resolve();
  expect(second.container.textContent).toBe("");
});

it("searches on request, previews and matches only after confirming", async () => {
  const search = vi.spyOn(api.integrations, "discogsSearch").mockResolvedValue({
    items: [
      {
        id: 7,
        url: "https://www.discogs.com/release/7",
        title: "Ada - Night Signals",
        year: "1994",
        country: "UK",
        labels: ["Harbour Records"],
        formats: ["Vinyl"],
        catalogueNumber: "HR 7",
      },
    ],
  });
  vi.spyOn(api.integrations, "discogsPreview").mockResolvedValue({ release: release(7) });
  const match = vi
    .spyOn(api.integrations, "discogsMatch")
    .mockImplementation((_, id) => Promise.resolve({ release: id ? release(id) : null }));
  render(<DiscogsMatch albumId={12} title="Night Signals" />);
  await openPanel();
  expect(search).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Search Discogs" }));
  await screen.findByText("1994 · UK · Vinyl · Harbour Records · HR 7");
  expect(screen.getByRole("link", { name: /Data provided by Discogs/ }).getAttribute("href")).toBe(
    "https://www.discogs.com/release/7",
  );
  fireEvent.click(screen.getByRole("button", { name: /^Preview Ada/ }));
  await screen.findByText("Lantern");
  expect(match).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Use this edition" }));
  await screen.findByText(/Matched to/);
  expect(match).toHaveBeenLastCalledWith(12, 7);
  fireEvent.click(screen.getByRole("button", { name: "Remove match" }));
  fireEvent.click(screen.getAllByRole("button", { name: "Remove match" }).at(-1) as HTMLElement);
  await screen.findByText(/Not matched/);
  expect(match).toHaveBeenLastCalledWith(12, null);
});

it("previews a typed release number and keeps the panel usable after a failure", async () => {
  const preview = vi
    .spyOn(api.integrations, "discogsPreview")
    .mockRejectedValueOnce(new Error("Discogs release not found."))
    .mockResolvedValue({ release: release(42) });
  render(<DiscogsMatch albumId={12} title="Night Signals" />);
  await openPanel();
  const field = screen.getByLabelText("Release number");
  fireEvent.change(field, { target: { value: "r42" } });
  fireEvent.click(screen.getByRole("button", { name: "Preview" }));
  await screen.findByRole("alert");
  fireEvent.click(screen.getByRole("button", { name: "Preview" }));
  await screen.findByRole("button", { name: "Use this edition" });
  expect(preview).toHaveBeenLastCalledWith(42);
});
