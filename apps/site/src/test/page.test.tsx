import { describe, expect, it } from "vitest";
import { render } from "../entry-server";

describe("the pre-rendered page", () => {
  it("renders the page title as its only top-level heading", () => {
    const html = render();
    expect(html.match(/<h1[ >]/g)).toHaveLength(1);
    expect(html).toMatch(/<h1[^>]*>Tonearm<\/h1>/);
  });
});
