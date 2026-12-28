import { expect, it } from "vitest";
import { ByteView } from "./byteView";

it("reuses a transfer range until the pointer, size or guest memory changes", () => {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const slot = new ByteView();
  const original = slot.get(memory.buffer, 8, 16);
  expect(slot.get(memory.buffer, 8, 16)).toBe(original);
  expect(slot.get(memory.buffer, 8, 4)).toHaveLength(4);
  const moved = slot.get(memory.buffer, 12, 4);
  expect(moved.byteOffset).toBe(12);
  moved[0] = 42;
  memory.grow(1);
  const next = slot.get(memory.buffer, 12, 4);
  expect(next === moved).toBe(false);
  expect(next[0]).toBe(42);
});
