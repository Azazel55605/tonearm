import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { Card } from "../musicCards";
import { MusicCards } from "./MusicCards";

beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
});

const card: Card = {
  id: "c".repeat(32),
  username: "Sam",
  label: "Sunday",
  shared: false,
  revision: 4,
  updatedAt: 1,
  selection: { type: "album", id: 12 },
  info: { title: "Drive", subtitle: "June", artworkId: null },
};
const button = (name: string) => screen.findByRole("button", { name });

beforeEach(() => {
  vi.spyOn(api.musicCards, "list").mockResolvedValue({ items: [card], next: null });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("Music cards in server admin", () => {
  it("finds another user's card and confirms a new assignment and sharing together", async () => {
    const replacement = { selection: { type: "album" as const, id: 5 }, title: "Stripes" };
    const choices = vi
      .spyOn(api.musicCards, "choices")
      .mockResolvedValue({ items: [replacement], next: null });
    const edit = vi.spyOn(api.musicCards, "edit").mockResolvedValue(undefined);
    render(<MusicCards />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "Sam" } });
    fireEvent.click(await button("Edit Sunday"));
    expect(api.musicCards.list).toHaveBeenCalledWith("Sam", 0);
    fireEvent.change(screen.getByLabelText("Card name"), { target: { value: "Dawn" } });
    fireEvent.click(await button("Change what plays"));
    fireEvent.click(await button("Choose Stripes"));
    expect(choices).toHaveBeenCalledWith(card.id, "album", "", 0);
    fireEvent.click(screen.getByRole("checkbox"));
    fireEvent.click(await button("Save changes"));
    expect(edit).not.toHaveBeenCalled();
    fireEvent.click(await button("Confirm changes"));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(edit).toHaveBeenCalledWith(card, {
      label: "Dawn",
      shared: true,
      selection: replacement.selection,
    });
  });

  it("allows revocation of a missing selection only after confirmation and reports conflicts", async () => {
    const missing = { ...card, info: null };
    vi.mocked(api.musicCards.list).mockResolvedValue({ items: [missing], next: null });
    const revoke = vi
      .spyOn(api.musicCards, "revoke")
      .mockRejectedValue(new Error("The card changed."));
    render(<MusicCards />);
    expect(await button("Reprint Sunday")).toHaveProperty("disabled", true);
    fireEvent.click(await button("Revoke Sunday"));
    expect(revoke).not.toHaveBeenCalled();
    fireEvent.click(await button("Revoke card"));
    expect((await screen.findByRole("alert")).textContent).toBe("The card changed.");
    expect(revoke).toHaveBeenCalledWith(missing);
  });

  it("reprints the existing card using an isolated preview and keeps its settings unchanged", async () => {
    const print = vi
      .spyOn(api.musicCards, "print")
      .mockResolvedValue({ html: "<section>Proof</section>", pageWidthMm: 85.6, pageHeightMm: 54 });
    const edit = vi.spyOn(api.musicCards, "edit");
    render(<MusicCards />);
    fireEvent.click(await button("Reprint Sunday"));
    const frame = await screen.findByTitle("Print preview");
    expect(frame.getAttribute("sandbox")).not.toContain("allow-scripts");
    expect(frame.getAttribute("srcdoc")).toContain("Proof");
    expect(print).toHaveBeenCalledWith(
      card.id,
      expect.objectContaining({ format: "wallet", paper: "single" }),
    );
    fireEvent.click(screen.getByRole("checkbox", { name: "Include cover art" }));
    await waitFor(() =>
      expect(print).toHaveBeenCalledWith(card.id, expect.objectContaining({ artwork: false })),
    );
    expect(edit).not.toHaveBeenCalled();
  });
});
