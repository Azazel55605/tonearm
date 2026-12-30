import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { TrackCredit } from "../types/credits";
import { CreditList, creditRole, groupCredits } from "./Credits";

afterEach(cleanup);

const credit = (personId: string, role: string, detail: string | null = null): TrackCredit => ({
  personId,
  name: personId,
  role,
  detail,
  musicBrainzId: null,
});

it("names every role, including ones it doesn't know", () => {
  expect(creditRole("mixEngineer")).toBe("Mix engineer");
  expect(creditRole("artDirector")).toBe("Art director");
  expect(creditRole("sleeve_notes")).toBe("Sleeve notes");
  expect(creditRole("")).toBe("Other");
});

it("orders roles and lists a person once per role with their instruments", () => {
  const groups = groupCredits([
    credit("Mara", "curator"),
    credit("Mara", "producer"),
    credit("Tove", "performer", "cello"),
    credit("Tove", "performer", "piano"),
    credit("Tove", "performer", "cello"),
  ]);
  expect(groups.map((g) => [g.role, g.people.map((p) => p.note)])).toEqual([
    ["performer", ["cello, piano"]],
    ["producer", [""]],
    ["curator", [""]],
  ]);
  const onPerson = vi.fn();
  const view = render(<CreditList groups={groups} onPerson={onPerson} />);
  fireEvent.click(screen.getByRole("button", { name: "Tove" }));
  expect(onPerson).toHaveBeenCalledWith(credit("Tove", "performer", "cello"));
  view.rerender(<CreditList groups={groups} />);
  expect(screen.queryByRole("button")).toBeNull();
});
