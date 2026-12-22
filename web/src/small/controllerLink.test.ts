import { afterEach, describe, expect, it, vi } from "vitest";
import { navItems, vstNavItems } from "../components/navigation/navItems";
import { connectController } from "./controllerLink";
import { readOutput, saveOutput, smallSources } from "./outputPreferences";
import { hostJson } from "../host";

vi.mock("../host", () => ({ hostJson: vi.fn() }));

class FakeSocket {
  static instances: FakeSocket[] = [];
  onmessage?: (event: { data: string }) => void;
  onclose?: () => void;
  close = vi.fn(() => this.onclose?.());
  constructor(public url: URL) {
    FakeSocket.instances.push(this);
  }
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  FakeSocket.instances = [];
});

describe("external SMALL display", () => {
  it("keeps SMALL out of every navigation list", () => {
    expect([...navItems, ...vstNavItems].map(item => item.path)).not.toContain("/small");
  });

  it("reads and writes each source through the local Desktop settings endpoint", async () => {
    const { signal } = new AbortController();
    for (const source of smallSources) {
      const settings = { enabled: true, source, transport: "usb" as const };
      vi.mocked(hostJson).mockResolvedValue(settings);
      await saveOutput(settings);
      expect(hostJson).toHaveBeenLastCalledWith("/api/v1/small/output", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(settings),
      });
      expect(await readOutput(signal)).toEqual(settings);
    }
    vi.mocked(hostJson).mockResolvedValue({ enabled: true, source: "Unknown" });
    await expect(readOutput(signal)).rejects.toThrow("Invalid SMALL settings");
  });

  it("retries a broken link and ignores stale messages after a source change or switch off", () => {
    vi.useFakeTimers();
    vi.stubGlobal("window", { location: { href: "http://127.0.0.1:3000/settings" }, setTimeout, clearTimeout });
    vi.stubGlobal("WebSocket", FakeSocket);
    const report = vi.fn();
    const stop = connectController("Live mixer", "usb", report, "test.color");
    const first = FakeSocket.instances[0];
    expect(first.url.href).toBe("ws://127.0.0.1:3000/api/v1/small/controller?source=Live+mixer&transport=usb&controller=test.color");
    first.onmessage?.({ data: "linked" });
    first.onclose?.();
    first.onmessage?.({ data: "linked" });
    expect(report.mock.calls).toEqual([["linked"], ["waiting"]]);
    vi.advanceTimersByTime(1500);
    expect(FakeSocket.instances).toHaveLength(2);
    stop();
    expect(FakeSocket.instances[1].close).toHaveBeenCalledOnce();
    const cancel = connectController("Patterns", "emulator", report);
    expect(FakeSocket.instances[2].url.searchParams.get("transport")).toBe("emulator");
    FakeSocket.instances[2].onclose?.();
    cancel();
    vi.advanceTimersByTime(3000);
    expect(FakeSocket.instances).toHaveLength(3);
  });
});
