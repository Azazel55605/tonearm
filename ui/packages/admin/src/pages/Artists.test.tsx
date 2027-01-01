import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { api } from "../api";
import { Artists } from "./Artists";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it("can browse past the first server page of artists", async () => {
  const read = vi.spyOn(api, "artists").mockImplementation(async (offset = 0) => ({
    offset,
    total: 3,
    limit: 2,
    items: (offset ? [3] : [1, 2]).map((id) => ({
      id,
      name: `Performer ${id}`,
      trackCount: 1,
      albumCount: 1,
      artworkId: null,
    })),
  }));
  render(<Artists />);
  await screen.findByText("Performer 2");
  fireEvent.click(screen.getByRole("button", { name: /Show more/ }));
  await screen.findByText("Performer 3");
  expect(read).toHaveBeenLastCalledWith(2, 120);
  expect(screen.getByText("Performer 1")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Show more/ })).toBeNull();
});
