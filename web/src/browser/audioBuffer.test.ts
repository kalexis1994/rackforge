import { afterEach, describe, expect, it, vi } from "vitest";
import {
  DEFAULT_WEB_BUFFER_FRAMES,
  openWebAudio,
  webRenderMode,
  webStreamHealth,
  webAudioTiming,
  requestedWebBufferFrames,
  webBufferChoices,
} from "./audioBuffer";

describe("web audio buffer choices", () => {
  it("shows only the fixed quantum on browsers without variable render support", () => {
    expect(webBufferChoices(false)).toEqual([128]);
    expect(requestedWebBufferFrames("256", false)).toBe(DEFAULT_WEB_BUFFER_FRAMES);
  });

  it("restores a supported size and rejects stale or malformed preferences", () => {
    expect(webBufferChoices(true)).toEqual([64, 128, 256, 512]);
    expect(requestedWebBufferFrames("64", true)).toBe(64);
    expect(requestedWebBufferFrames("64", false)).toBe(128);
    expect(requestedWebBufferFrames("256", true)).toBe(256);
    for (const stored of [null, "", "32", "1024", "garbage"]) {
      expect(requestedWebBufferFrames(stored, true)).toBe(256);
    }
  });
});

describe("web audio timing", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("retries with the browser default when the requested quantum is rejected", () => {
    const calls: AudioContextOptions[] = [];
    vi.stubGlobal("AudioContext", class {
      constructor(options: AudioContextOptions) {
        calls.push(options);
        if ("renderSizeHint" in options) throw new DOMException("size", "NotSupportedError");
      }
    });
    openWebAudio(64, true);
    expect(calls).toEqual([{ latencyHint: "interactive", renderSizeHint: 64 }, { latencyHint: "interactive" }]);
  });

  it("keeps the active render budget separate from device estimates", () => {
    const audio = { sampleRate: 48000, baseLatency: 0.005, outputLatency: 0.012 };
    expect(webAudioTiming(audio, 64)).toEqual({
      block_budget_ms: 64 / 48, base_latency_ms: 5, output_latency_ms: 12,
    });
    expect(webAudioTiming({ ...audio, outputLatency: NaN }, 128).output_latency_ms).toBeUndefined();
    expect(webAudioTiming({ ...audio, outputLatency: 0 }, 128).output_latency_ms).toBeUndefined();
  });
});

describe("browser DSP diagnostics", () => {
  it("can force a sequential start without overriding a saved serial preference", () => {
    expect(webRenderMode("?dsp=serial", "auto")).toBe("serial");
    expect(webRenderMode("", "auto")).toBe("auto");
    expect(webRenderMode("?dsp=unrecognized", "serial")).toBe("serial");
  });

  it("reports actual output underruns only when the browser measures them", () => {
    const clock = { sampleRate: 48000, baseLatency: 0.01, outputLatency: 0.04 };
    expect(webAudioTiming(clock, 256)).not.toHaveProperty("xruns");
    for (const count of [0, 14]) {
      expect(webAudioTiming({ ...clock, playbackStats: { underrunEvents: count } }, 256).xruns).toBe(count);
    }
  });

  it("reports both types of pool failures and distinguishes a stopped engine", () => {
    expect(webStreamHealth(true, 16, 14)).toBe("warning");
    expect(webStreamHealth(true, 0, 1)).toBe("warning");
    expect(webStreamHealth(true, 1, 0)).toBe("warning");
    expect(webStreamHealth(true, 0, 0)).toBe("running");
    expect(webStreamHealth(false, 16, 14)).toBe("lost");
  });
});
