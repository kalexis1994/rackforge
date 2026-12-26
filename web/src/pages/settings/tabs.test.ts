import { describe, expect, it } from "vitest";
import { isSettingsTab, settingsTabsFor } from "./tabs";

describe("project recovery settings", () => {
  it("exposes history only to a local host advertising recovery", () => {
    expect(isSettingsTab("recovery", false, true)).toBe(true);
    expect(isSettingsTab("recovery", false)).toBe(false);
    expect(isSettingsTab("recovery", true, true)).toBe(false);
    expect(settingsTabsFor(false, true).filter(([id]) => id === "recovery")).toHaveLength(1);
    expect(isSettingsTab("network", true, true)).toBe(false);
  });
});
