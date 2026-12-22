import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { SmallOutputCard } from "./SmallOutputCard";
import type { SmallOutput } from "../../small/useSmallOutput";

function renderOutput(overrides: Partial<SmallOutput>) {
  const output: SmallOutput = {
    busy: false,
    enabled: false,
    source: "Session",
    status: "waiting",
    change: vi.fn(),
    ...overrides,
  };
  return renderToStaticMarkup(<SmallOutputCard output={output} />);
}

describe("SMALL controller settings", () => {
  it("offers a source before activation and renders no local display", () => {
    const html = renderOutput({});
    expect(html).toContain('aria-checked="false"');
    expect(html).toContain('value="Session" selected=""');
    expect(html).not.toContain("Waiting for controller");
    expect(html).not.toContain("<canvas");
  });

  it("shows connection state separately from the switch", () => {
    const waiting = renderOutput({ enabled: true });
    expect(waiting).toContain('aria-checked="true"');
    expect(waiting).toContain("Waiting for controller");
    const connected = renderOutput({ enabled: true, source: "Components", status: "linked" });
    expect(connected).toContain("Connected");
    expect(connected).toContain("Demo controls only");
    expect(connected).not.toContain("Waiting for controller");
  });
});
