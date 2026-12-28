import { afterEach, expect, it, vi } from "vitest";
import { setTypingKeyboardEnabled, typingKeyboardEnabled, TYPING_KEYBOARD_STORAGE } from "./typingKeyboard";

afterEach(() => vi.unstubAllGlobals());

it.each([[null, true], ["1", true], ["0", false]] as const)(
  "reads the typing keyboard preference %s",
  (stored, expected) => {
    const getItem = vi.fn(() => stored);
    vi.stubGlobal("localStorage", { getItem });
    expect(typingKeyboardEnabled()).toBe(expected);
    expect(getItem).toHaveBeenCalledWith(TYPING_KEYBOARD_STORAGE);
  },
);

it("keeps the keyboard switch usable when storage is unavailable", () => {
  vi.stubGlobal("window", new EventTarget());
  vi.stubGlobal("localStorage", undefined);
  expect(typingKeyboardEnabled()).toBe(true);
  setTypingKeyboardEnabled(false);
  expect(typingKeyboardEnabled()).toBe(false);
  const setItem = vi.fn();
  vi.stubGlobal("localStorage", { setItem });
  setTypingKeyboardEnabled(true);
  expect(setItem).toHaveBeenCalledWith(TYPING_KEYBOARD_STORAGE, "1");
});
