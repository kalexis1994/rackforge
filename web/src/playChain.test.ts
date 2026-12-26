import { describe, expect, it } from "vitest";
import {
  MAX_PLAY_CHAIN_EFFECTS,
  chainOf,
  chainToAdopt,
  effectPlugins,
  emptyChain,
  isAddableSuggestion,
  sameChain,
  suggestedEffects,
  withEffect,
  withEffectEnabled,
  withEffectMoved,
  withSuggestedEffects,
  withoutEffect,
} from "./playChain";
import type { PluginInstance, PluginWebDescriptor } from "./types";

function descriptor(
  id: string,
  kind: PluginWebDescriptor["kind"],
  active = true,
): PluginWebDescriptor {
  return {
    plugin_id: id,
    plugin_name: id.split(".").pop() ?? id,
    version: "1.0.0",
    kind,
    active,
    managed: true,
    api_version: 1,
    surfaces: [],
    resources: [],
  };
}

function instance(pluginId: string): PluginInstance {
  return {
    instance_id: `play.${pluginId}`,
    plugin_id: pluginId,
    plugin_name: pluginId,
    ui_layouts: [],
    config_available: false,
    sounds: [],
  } as unknown as PluginInstance;
}

it("opens Concert Grand with warm hall only on an undecided chain", () => {
  const room = descriptor("org.rackforge.rf-reverb", "effect");
  const piano = { ...descriptor("org.rackforge.concert-grand", "instrument"),
    suggested_chain: [{ plugin: room.plugin_id, preset: "sala_calida" }] };
  const available = [instance(room.plugin_id)];
  const start = (chains: ReturnType<typeof emptyChain>[]) =>
    chainToAdopt("piano", chains, piano.suggested_chain, [room], available);
  const expected = withEffect(emptyChain("piano"), room.plugin_id, "sala_calida");
  expect(start([])).toEqual(expected);
  expect(start([expected])).toBeNull();
  expect(start([emptyChain("piano")])).toBeNull();
  expect(chainToAdopt("piano", [], piano.suggested_chain, [], [])).toBeNull();
});

it("allows on-demand effects but excludes the source, duplicates and disabled effects", () => {
  const plugins = ["source", "room", "muted"].map((id) => ({
    ...descriptor(id, "effect", id !== "muted"), chainable: true,
  }));
  const suggested = ["source", "room", "muted", "room"].map((plugin) => ({ plugin }));
  expect(chainToAdopt("new", [emptyChain("other")], suggested, plugins, [], "source"))
    .toEqual(withEffect(emptyChain("new"), "room"));
});

describe("the PLAY chain", () => {
  it("appends effects under ids no other effect holds", () => {
    let chain = withEffect(emptyChain("live.main.instrument.1"), "org.rackforge.rig");
    chain = withEffect(chain, "org.rackforge.rig");
    expect(chain.effects.map((effect) => effect.id)).toEqual(["fx-1", "fx-2"]);
    chain = withoutEffect(chain, "fx-1");
    chain = withEffect(chain, "org.rackforge.rig");
    expect(chain.effects.map((effect) => effect.id)).toEqual(["fx-2", "fx-1"]);
  });

  it("stops at the host's ceiling", () => {
    let chain = emptyChain("p");
    for (let n = 0; n < MAX_PLAY_CHAIN_EFFECTS + 2; n += 1) chain = withEffect(chain, "a");
    expect(chain.effects).toHaveLength(MAX_PLAY_CHAIN_EFFECTS);
  });

  it("moves an effect one place and stays put at the ends", () => {
    let chain = withEffect(withEffect(emptyChain("p"), "a"), "b");
    chain = withEffectMoved(chain, "fx-2", -1);
    expect(chain.effects.map((effect) => effect.plugin_id)).toEqual(["b", "a"]);
    expect(withEffectMoved(chain, "fx-2", -1)).toBe(chain);
    expect(withEffectMoved(chain, "fx-1", 1)).toBe(chain);
    expect(withEffectMoved(chain, "missing", 1)).toBe(chain);
  });

  it("toggles an effect without touching the others", () => {
    const chain = withEffectEnabled(
      withEffect(withEffect(emptyChain("p"), "a"), "b"),
      "fx-1",
      false,
    );
    expect(chain.effects.map((effect) => effect.enabled)).toEqual([false, true]);
  });

  it("finds the instrument's chain in the session, or none", () => {
    const chains = [withEffect(emptyChain("a"), "x"), withEffect(emptyChain("b"), "y")];
    expect(chainOf(chains, "b").effects[0].plugin_id).toBe("y");
    expect(chainOf(chains, "c")).toEqual(emptyChain("c"));
    expect(chainOf(undefined, "a")).toEqual(emptyChain("a"));
  });

  it("knows when two chains would sound the same", () => {
    const chain = withEffect(withEffect(emptyChain("p"), "a"), "b");
    expect(sameChain(chain, { ...chain, effects: [...chain.effects] })).toBe(true);
    expect(sameChain(chain, withEffectEnabled(chain, "fx-1", false))).toBe(false);
    expect(sameChain(chain, withEffectMoved(chain, "fx-2", -1))).toBe(false);
    expect(sameChain(chain, withoutEffect(chain, "fx-2"))).toBe(false);
  });

  it("counts an effect's program as part of how the chain sounds", () => {
    const chain = withEffect(withEffect(emptyChain("p"), "a"), "b");
    const onProgram = (program_id: string | null | undefined) => ({
      ...chain,
      effects: chain.effects.map((effect, index) =>
        index === 0 ? { ...effect, program_id } : effect,
      ),
    });
    expect(sameChain(onProgram("glue"), onProgram("glue"))).toBe(true);
    expect(sameChain(onProgram("glue"), onProgram("punch"))).toBe(false);
    // No program and a program the session reports as null are the same.
    expect(sameChain(onProgram(undefined), onProgram(null))).toBe(true);
  });

  it("offers only the installed, enabled effects the host has loaded, by name", () => {
    const plugins = [
      descriptor("org.rackforge.zeta", "effect"),
      descriptor("org.rackforge.piano", "instrument"),
      descriptor("org.rackforge.alpha", "effect"),
      descriptor("org.rackforge.off", "effect", false),
      descriptor("org.rackforge.unloaded", "effect"),
    ];
    const instances = [instance("org.rackforge.zeta"), instance("org.rackforge.alpha")];
    expect(effectPlugins(plugins, instances).map((plugin) => plugin.plugin_id)).toEqual([
      "org.rackforge.alpha",
      "org.rackforge.zeta",
    ]);
    expect(effectPlugins(plugins).map((plugin) => plugin.plugin_id)).toContain(
      "org.rackforge.unloaded",
    );
  });

  it("offers a pedalboard after an instrument, but never after itself", () => {
    const rig = { ...descriptor("org.rackforge.rig", "effect"), play_source: true };
    const plugins = [rig, descriptor("org.rackforge.eq", "effect")];
    // After a piano, keys through a pedalboard.
    expect(effectPlugins(plugins, undefined, "org.rackforge.piano").map((p) => p.plugin_id))
      .toEqual(["org.rackforge.eq", "org.rackforge.rig"]);
    // With the pedalboard itself on stage, only what follows it.
    expect(effectPlugins(plugins, undefined, "org.rackforge.rig").map((p) => p.plugin_id))
      .toEqual(["org.rackforge.eq"]);
  });

  it("offers an effect a host builds on demand, loaded or not", () => {
    const onDemand = { ...descriptor("org.rackforge.comp", "effect"), chainable: true };
    const plugins = [onDemand, descriptor("org.rackforge.unloaded", "effect")];
    expect(effectPlugins(plugins, []).map((plugin) => plugin.plugin_id)).toEqual([
      "org.rackforge.comp",
    ]);
  });

  it("adopts what the instrument asks for when it has never had a chain", () => {
    const plugins = [
      descriptor("org.rackforge.comp", "effect"),
      descriptor("org.rackforge.limiter", "effect"),
      descriptor("org.rackforge.absent", "effect"),
    ];
    const instances = [instance("org.rackforge.comp"), instance("org.rackforge.limiter")];
    const suggested = [
      { plugin: "org.rackforge.comp", preset: "piano_glue" },
      { plugin: "org.rackforge.absent" },
      { plugin: "org.rackforge.limiter", preset: "transparent" },
    ];
    const adopted = chainToAdopt("play.piano", [], suggested, plugins, instances);
    expect(adopted).toEqual({
      instrument_id: "play.piano",
      effects: [
        { id: "fx-1", plugin_id: "org.rackforge.comp", enabled: true, program_id: "piano_glue" },
        {
          id: "fx-2",
          plugin_id: "org.rackforge.limiter",
          enabled: true,
          program_id: "transparent",
        },
      ],
    });
  });

  it("leaves the player's own answer alone, including an empty chain", () => {
    const plugins = [descriptor("org.rackforge.comp", "effect")];
    const instances = [instance("org.rackforge.comp")];
    const suggested = [{ plugin: "org.rackforge.comp" }];
    const decided = [emptyChain("play.piano")];
    expect(chainToAdopt("play.piano", decided, suggested, plugins, instances)).toBeNull();
    expect(chainToAdopt("play.piano", [], undefined, plugins, instances)).toBeNull();
    // An instrument whose suggestions this host cannot build adopts nothing.
    expect(chainToAdopt("play.piano", [], suggested, plugins, [])).toBeNull();
  });

  it("resolves the instrument's suggestions against the catalog and the chain", () => {
    const plugins = [descriptor("org.rackforge.rig", "effect")];
    const chain = withEffect(emptyChain("p"), "org.rackforge.rig");
    const resolved = suggestedEffects(
      [{ plugin: "org.rackforge.rig", preset: "Clean" }, { plugin: "org.rackforge.limiter" }],
      plugins,
      chain,
    );
    expect(resolved).toEqual([
      { plugin_id: "org.rackforge.rig", preset: "Clean", descriptor: plugins[0], inChain: true },
      { plugin_id: "org.rackforge.limiter", preset: null, descriptor: null, inChain: false },
    ]);
    expect(suggestedEffects(undefined, plugins, chain)).toEqual([]);
  });
});

it("adds a suggested effect on the program the instrument named", () => {
  const chain = withEffect(
    { instrument_id: "desktop.piano", effects: [] },
    "org.rackforge.rf-comp",
    "piano_glue",
  );
  expect(chain.effects).toEqual([
    {
      id: "fx-1",
      plugin_id: "org.rackforge.rf-comp",
      enabled: true,
      program_id: "piano_glue",
    },
  ]);
  // Added by hand from the picker, it arrives on the plugin's own default.
  const plain = withEffect({ instrument_id: "desktop.piano", effects: [] }, "org.rackforge.rf-eq");
  expect(plain.effects[0]).not.toHaveProperty("program_id");
});

/**
 * An instrument suggesting a chain is making one recommendation, not a list
 * of unrelated ones: the Concert Grand asks for glue and then a ceiling, in
 * that order, each on a named preset. Taking the whole recommendation costs
 * one decision — and still only ever when somebody asks for it.
 */
describe("taking the whole suggestion", () => {
  const installed = [
    descriptor("org.rackforge.rf-comp", "effect"),
    descriptor("org.rackforge.rf-limiter", "effect"),
  ];
  const suggestion = [
    { plugin: "org.rackforge.rf-comp", preset: "piano_glue" },
    { plugin: "org.rackforge.rf-limiter", preset: "transparent" },
  ];

  it("adds them in the order the instrument asked for, on the presets it named", () => {
    const empty = emptyChain("desktop.piano");
    const chain = withSuggestedEffects(empty, suggestedEffects(suggestion, installed, empty));
    expect(chain.effects.map((effect) => [effect.plugin_id, effect.program_id])).toEqual([
      ["org.rackforge.rf-comp", "piano_glue"],
      ["org.rackforge.rf-limiter", "transparent"],
    ]);
  });

  it("leaves alone what the player already took", () => {
    const started = withEffect(emptyChain("desktop.piano"), "org.rackforge.rf-comp", "piano_glue");
    const chain = withSuggestedEffects(started, suggestedEffects(suggestion, installed, started));
    expect(chain.effects).toHaveLength(2);
    expect(chain.effects.filter((e) => e.plugin_id === "org.rackforge.rf-comp")).toHaveLength(1);
  });

  it("skips what is not installed rather than inventing it", () => {
    const empty = emptyChain("desktop.piano");
    const partial = suggestedEffects(suggestion, [installed[0]], empty);
    const chain = withSuggestedEffects(empty, partial);
    expect(chain.effects.map((effect) => effect.plugin_id)).toEqual(["org.rackforge.rf-comp"]);
  });

  it("stops at the ceiling the host enforces", () => {
    let full = emptyChain("desktop.piano");
    for (let n = 0; n < MAX_PLAY_CHAIN_EFFECTS; n += 1) full = withEffect(full, `filler-${n}`);
    const chain = withSuggestedEffects(full, suggestedEffects(suggestion, installed, full));
    expect(chain.effects).toHaveLength(MAX_PLAY_CHAIN_EFFECTS);
  });

  it("changes nothing when there is nothing left to take", () => {
    let chain = withEffect(emptyChain("desktop.piano"), "org.rackforge.rf-comp", "piano_glue");
    chain = withEffect(chain, "org.rackforge.rf-limiter", "transparent");
    const again = withSuggestedEffects(chain, suggestedEffects(suggestion, installed, chain));
    expect(again).toEqual(chain);
  });

  it("knows which suggestions are still open to the player", () => {
    const started = withEffect(emptyChain("desktop.piano"), "org.rackforge.rf-comp");
    const resolved = suggestedEffects(suggestion, [installed[0]], started);
    expect(resolved.map(isAddableSuggestion)).toEqual([false, false]);
    const fresh = suggestedEffects(suggestion, installed, emptyChain("desktop.piano"));
    expect(fresh.map(isAddableSuggestion)).toEqual([true, true]);
  });
});
