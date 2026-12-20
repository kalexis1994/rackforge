import { describe, expect, it } from "vitest";
import { decodeFrame, displays, keyGesture, writeDisplay } from "./surface";

const lights = [[141, 244, 131], [85, 224, 230], [85, 224, 230], [255, 146, 128]];

describe("SMALL LCD transport", () => {
  it("reads vertical pages at odd and standard resolutions", () => {
    for (const size of [...displays, { width: 99, height: 41 }]) {
      const bytes = new Uint8Array(size.width * Math.ceil(size.height / 8));
      bytes[0] = 129;
      bytes[size.width + 1] = 1;
      bytes[bytes.length - 1] = 1 << ((size.height - 1) % 8);
      const data = {
        ...size, format: "mono" as const, pixels: btoa(String.fromCharCode(...bytes)), description: "PLAY", revision: 1, lights, enabled: [true, true, true, true],
        keys: ["OK", "PREV", "NEXT", "BACK"],
      };
      const frame = decodeFrame(data, data);
      expect(frame.lights).toEqual(lights);
      expect(frame.animated).toBe(false);
      expect(decodeFrame({ ...data, animated: true }, data).animated).toBe(true);
      expect(() => decodeFrame({ ...data, animated: "yes" }, data)).toThrow();
      expect(() => decodeFrame({ ...data, lights: [[0, 0, 256], ...lights.slice(1)] }, data)).toThrow();
      expect(() => decodeFrame({ ...data, lights: lights.slice(1) }, data)).toThrow();
      const buffer = new Uint8ClampedArray(size.width * size.height * 4);
      writeDisplay(frame, buffer);
      const pixelAt = (x: number, y: number) => buffer[4 * (y * size.width + x)] === 13;
      expect(pixelAt(0, 0)).toBe(true);
      expect(pixelAt(0, 7)).toBe(true);
      expect(pixelAt(0, 8)).toBe(false);
      expect(pixelAt(1, 8)).toBe(true);
      expect(pixelAt(size.width - 1, size.height - 1)).toBe(true);
      expect(() => decodeFrame({ ...data, pixels: "" }, data)).toThrow();
      expect(() => decodeFrame({ ...data, width: 42 }, data)).toThrow();
      expect(() => decodeFrame({ ...data, revision: -1 }, data)).toThrow();
      expect(() => decodeFrame({ ...data, enabled: ["false", true, true, true] }, data)).toThrow();
    }
  });

  it("decodes the three RGB channels and big-endian 565 without changing geometry", () => {
    for (const format of ["rgb888", "rgb565"] as const) {
      const bytes = format === "rgb888" ? [255,0,0, 0,255,0, 0,0,255] : [248,0, 7,224, 0,31];
      const size = { width: 3, height: 1, format };
      const frame = decodeFrame({
        ...size, pixels: btoa(String.fromCharCode(...bytes)), description: "PLAY", revision: 1, lights, enabled: [true, true, true, true], keys: ["OK","<",">","BACK"],
      }, size);
      const out = new Uint8ClampedArray(12);
      writeDisplay(frame, out);
      expect([...out]).toEqual([255,0,0,255, 0,255,0,255, 0,0,255,255]);
      expect(() => decodeFrame({ ...frame, format: "mono" }, size)).toThrow();
    }
  });

  it("keeps encoder and long presses distinct from soft-key taps", () => {
    expect(keyGesture("Enter", false)).toBe("push");
    expect(keyGesture("1", false)).toBe("confirm");
    expect(keyGesture("ArrowLeft", false)).toBe("left");
    expect(keyGesture("2", true)).toBe("hold_previous");
    expect(keyGesture("Escape", true)).toBe("hold_back");
    expect(keyGesture("a", false)).toBeUndefined();
  });
});
