import { describe, expect, it } from "vitest";
import { resolveSmallPair, SmallMidi } from "./smallMidi";
import type { EngineCommand } from "./protocol";

const port = { name: "RackForge SMALL MIDI", state: "connected", id: "rf" };

describe("SMALL Web MIDI", () => {
  it("reserves only one dedicated pair and ignores disconnected ports", () => {
    const stock = { ...port, name: "KeyLab Essential 61 mk3" };
    expect(resolveSmallPair([stock], [stock])).toBeNull();
    expect(resolveSmallPair([stock, port], [{ ...port, state: "disconnected" }, port]))
      .toEqual({ input: port, output: port });
    expect(resolveSmallPair([port, port], [port])).toBeTypeOf("string");
    expect(resolveSmallPair([], [port])).toBeTypeOf("string");
  });

  it("releases only this session's notes and expression once", () => {
    const sent: EngineCommand[] = [];
    const instance = new SmallMidi({ ...port, onmidimessage: null }, { ...port, send() {} },
      (cmd) => sent.push(cmd));
    instance["midi"]([144, 62, 75]);
    instance["midi"]([153, 36, 90]);
    instance["midi"]([137, 36, 0]);
    instance["midi"]([176, 64, 127]);
    instance["midi"]([224, 5, 66]);
    sent.length = 0;
    instance.stop();
    instance.stop();
    expect(sent).toEqual([
      { kind: "midi", data: [176, 64, 0], length: 3 },
      { kind: "midi", data: [128, 62, 0], length: 3 },
      { kind: "midi", data: [224, 0, 64], length: 3 },
      { kind: "controller_connection", connected: false },
    ]);
  });
});
