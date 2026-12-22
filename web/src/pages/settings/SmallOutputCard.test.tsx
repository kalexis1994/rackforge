import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { SmallOutputCard } from "./SmallOutputCard";
import type { SmallOutput } from "../../small/useSmallOutput";

function renderOutput(overrides: Partial<SmallOutput>) {
  const output: SmallOutput = {
    busy: false,
    enabled: false,
    source: "Session",
    transport: "usb",
    destinations: [],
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

  it("uses the installed driver for color resolution and refresh capability", () => {
    const html = renderOutput({
      controller: "test.color",
      destinations: [{ id: "test.color", name: "Studio", display: { width: 320, height: 180, format: "rgb565_be", max_fps: 60 } }],
    });
    expect(html).toContain('value="package:test.color" selected=""');
    expect(html).toContain("320 × 180 · Color · Up to 60 FPS");
    expect(html).not.toContain("KeyLab");
  });

  it("shows connection state separately from the switch", () => {
    const waiting = renderOutput({ enabled: true });
    expect(waiting).toContain('aria-checked="true"');
    expect(waiting).toContain("Waiting for controller");
    expect(waiting).toContain('value="usb" selected=""');
    expect(waiting).not.toContain("bridge");
    const emulator = renderOutput({ enabled: true, transport: "emulator" });
    expect(emulator).toContain('value="emulator" selected=""');
    expect(emulator).toContain("Start the local SMALL emulator");
    const connected = renderOutput({ enabled: true, source: "Components", status: "linked" });
    expect(connected).toContain("Connected");
    expect(connected).toContain("Demo controls only");
    expect(connected).not.toContain("Waiting for controller");
  });
});
