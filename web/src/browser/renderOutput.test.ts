import { expect, it } from "vitest";
import { RenderOutput } from "./renderOutput";

it("tracks new samples, moved pointers, resizing and WASM memory growth", () => {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const render = new RenderOutput();
  const out = [new Float32Array(128), new Float32Array(128)];
  for (const [pointer, frames, value] of [[8, 64, 1], [8, 64, 2], [16, 64, 3], [16, 128, 4], [16, 128, 5]]) {
    if (value === 5) memory.grow(1);
    const input = new Float32Array(memory.buffer, pointer, frames * 2);
    for (let i = 0; i < frames; i++) input.set([i + value, -i - value], i * 2);
    render.copy(memory.buffer, pointer, frames, 2, out);
    expect(out[0][frames - 1]).toBe(frames - 1 + value);
    expect(out[1][0]).toBe(-value);
  }
  render.copy(memory.buffer, 16, 64, 1, out);
  expect(out[0][1]).toBe(-5);
  expect(out[1][1]).toBe(-5);
});
