import { describe, expect, it } from "vitest";
import { DEFAULT_IDLE_DAYS, daysText, parseIdleSection } from "./model";

describe("parseIdleSection", () => {
  it("defaults to on at 2 days for anything missing or malformed", () => {
    for (const raw of [undefined, null, 3, "on", [], {}]) {
      expect(parseIdleSection(raw)).toEqual({ on: true, days: DEFAULT_IDLE_DAYS });
    }
  });

  it("keeps a saved state and an offered limit only", () => {
    expect(parseIdleSection({ on: false, days: 7 })).toEqual({ on: false, days: 7 });
    expect(parseIdleSection({ on: "no", days: 4 })).toEqual({ on: true, days: DEFAULT_IDLE_DAYS });
  });
});

describe("daysText", () => {
  it("counts days", () => {
    expect(daysText(1)).toBe("1 day");
    expect(daysText(2)).toBe("2 days");
  });
});
