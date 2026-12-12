import { describe, expect, it } from "vitest";
import {
  changeField,
  changeOp,
  defaultRule,
  emptyRules,
  listeningLength,
  ruleError,
  rulesError,
  trackCount,
  valueKind,
} from "./rules";

describe("smart playlist rules", () => {
  it("start with one title rule and match the server's messages", () => {
    const r = emptyRules();
    expect(r).toEqual({ match: "all", rules: [defaultRule()], sort: "random", limit: null });
    expect(ruleError(defaultRule())).toBe("Enter some text to match.");
    expect(ruleError({ field: "year", op: "is", value: 99 })).toBe(
      "Enter a year between 1000 and 2999.",
    );
    expect(ruleError({ field: "year", op: "between", value: [1960, 1970] })).toBeNull();
    expect(ruleError({ field: "bitDepth", op: "is", value: 20 })).toBe("Choose a bit depth.");
    expect(ruleError({ field: "codec", op: "is", value: "" })).toBe("Choose a codec.");
    expect(ruleError({ field: "playCount", op: "atLeast", value: 1.5 })).toBe(
      "Enter a number between 0 and 100,000.",
    );
    expect(
      ruleError({ field: "lastPlayed", op: "inTheLast", value: { amount: 0, unit: "days" } }),
    ).toBe("Enter a number of days, weeks or months.");
    expect(rulesError({ ...r, rules: [] })).toBe("Add at least one rule.");
    expect(rulesError({ ...r, limit: 0 })).toBe("Enter a limit between 1 and 10,000 tracks.");
    expect(rulesError({ ...r, rules: Array.from({ length: 21 }, defaultRule) })).toBe(
      "A smart playlist can have at most 20 rules.",
    );
  });

  it("reset the operator and value when the field changes", () => {
    expect(changeField(defaultRule(), "favourite")).toEqual({
      field: "favourite",
      op: "is",
      value: true,
    });
    expect(changeField(defaultRule(), "lastPlayed")).toEqual({
      field: "lastPlayed",
      op: "inTheLast",
      value: { amount: 30, unit: "days" },
    });
    expect(valueKind("year", "between")).toBe("years");
  });

  it("keep a year when switching to and from between", () => {
    const y = { field: "year" as const, op: "is" as const, value: 1975 };
    expect(changeOp(y, "between")).toEqual({ field: "year", op: "between", value: [1975, 1975] });
    expect(changeOp({ field: "year", op: "between", value: [1960, 1970] }, "before")).toEqual({
      field: "year",
      op: "before",
      value: 1960,
    });
  });

  it("describe counts and lengths", () => {
    expect(trackCount(1)).toBe("1 track");
    expect(trackCount(1214)).toBe("1,214 tracks");
    expect(listeningLength(54_120_000)).toBe("15 h 2 min");
    expect(listeningLength(42 * 60_000)).toBe("42 min");
  });
});
