# SMALL interfaces for plugins

Place an optional `metadata/small.json` next to the package parameter
schema. Include the file when packaging the plugin. It applies to the
**Play â†’ instrument** browser and to effect parameter pages on Desktop.
The existing controller protocol, LITTLE and web UI are unchanged.

At 192 Ã— 104 pixels and above, SMALL uses proportional type and wider
spacing for program titles, menus, header status and soft keys. The host
measures the text at the display's physical resolution. Keep names readable
on the compact layout too. Color is negotiated separately. Active rows use
distinct accents on color panels and retain their numbers on one-bit panels.

Review the Home, carousel and parameter editor at 128 Ã— 64, 240 Ã— 128
and 480 Ã— 272. The first uses the compact grid. The other two share
adaptive controls, with curved edges drawn at the physical resolution.
The selected sound scrolls only when it cannot fit at a readable size.
Choice markers show relative position when a list has more choices than
visible ticks. A plugin supplies the same menu and control IDs at every size.

The following minimal example assumes that page `sound` contains a unitless
floating-point parameter named `brightness` in the range 0 to 1.

```json
{
  "schema_version": 1,
  "plugin_id": "org.example.instrument",
  "pages": [
    {
      "page": "sound",
      "title": "Sound",
      "layout": "portrait",
      "accent": "gold",
      "controls": [
        {
          "parameter": "brightness",
          "label": "Brightness",
          "widget": "knob",
          "format": "percent"
        }
      ]
    }
  ]
}
```

## Opening an instrument

The host always builds a carousel for standalone Play instruments. Without
a Home it opens immediately, including for version 1 packages and plugins
without a SMALL file. The host supplies Presets, Programs and, when the
instrument has editable pages, Controls. Presets includes Save Current even
before the first preset exists. Rack slots and effects retain their own menus.

Version 2 adds optional `home`, `menu` and `programs` declarations. The following example
assumes the instrument has a `rotary` parameter page with `speed` and `mix`.

```json
{
  "schema_version": 2,
  "plugin_id": "org.example.instrument",
  "home": {
    "layout": "dashboard",
    "components": [
      { "type": "indicator", "parameter": "speed", "label": "Speed" },
      { "type": "indicator", "parameter": "mix", "label": "Mix" }
    ]
  },
  "menu": {
    "layout": "carousel",
    "items": [
      { "target": "programs" },
      { "target": "presets" },
      { "target": "page:rotary", "parameter": "speed", "label": "Rotor" },
      { "target": "controls" }
    ]
  }
}
```

* A dashboard includes up to two indicators. An optional drawbar bank
  comes first, for example
  `{ "type": "drawbars", "page": "organ", "bank": "Upper B" }`.
  Declare at least one component. If the current schema cannot resolve
  the full dashboard, the controller opens the carousel.
* MENU (button 1) opens the carousel. Turning the encoder or using buttons
  2 and 3 moves focus. Clicking the encoder opens the focused component.
  On narrow displays only that component's name and value are shown.
* Carousel entries accept a label and an illustration. The host appends
  omitted standard destinations and skips unavailable shortcuts. Page
  shortcuts can focus a parameter belonging to that page. The package
  cannot send commands or change the host's parameter order.
* BACK returns from a shortcut to the originating view. From the carousel
  it returns to the dashboard if available, otherwise to Play. From the
  dashboard it returns to Play. In the value editor button 4 remains Undo.
* Controller integrations use `Menu::apply_small_input` for every gesture,
  including batches, and `render_small_with_interface` with the same lookup.
  Native LITTLE input continues to use `apply_input`.

## Paged instrument Home

Version 2 also accepts a Home with layout "instrument" and 2–12 sections.
Each section declares a title, diagram and up to six controls. A control
binds an existing writable parameter ID to a short label. Use up to three
ASCII capitals for compact six-control panels. Buttons 2 and 3 cycle sections.
Turn the encoder to focus a control and press it to visit its parameter page.
Back returns to the same section. Menu and Programs remain host destinations.
Changing sections leaves physical control assignments untouched.

Diagrams use normalized values in binding order. They illustrate settings
and do not sample audio. The required leading controls are listed below.
Additional bindings appear beside them in the same bank.

| Diagram | Leading controls |
| --- | --- |
| oscillator | Pulse width, pulse enabled, saw enabled |
| low_pass | Cutoff, resonance |
| adsr | Attack, decay, sustain, release |
| modulation | Rate, delay |
| stereo | Chorus mode |

Example section from an envelope panel

```json
{
  "title": "ENV",
  "diagram": "adsr",
  "controls": [
    {"parameter": "env-attack", "label": "A"},
    {"parameter": "env-decay", "label": "D"},
    {"parameter": "env-sustain", "label": "S"},
    {"parameter": "env-release", "label": "R"}
  ]
}
```

## Acoustic piano panels

The following diagrams expect controls in the order shown. Artwork follows
the current settings, including the action type and lid opening.

| Diagram | Controls |
| --- | --- |
| `grand_piano` | Lid opening, brightness, output level |
| `piano_action` | Action type, dynamics, strike point |
| `piano_strings` | Length, tension, unison, optional reference pitch |
| `dampers` | Decay, damper strength, last damped note |
| `microphones` | Distance, stereo width, pattern, gain |
| `acoustic_room` | Room size, wall hardness, air |
| `key_attack` | Thump and chiff |
| `mechanical_noise` | Action, release and pedal levels |

A final binding beyond the diagram's minimum count may declare
`"optional": true`. SMALL omits that row and its encoder stop when the
installed schema lacks a writable parameter. Required bindings still
participate in the normal fallback checks.

## Illustrated instrument sections

Use `illustrated` with three editable controls. The first control supplies
the artwork through its page frames. Enum frames follow schema choice order,
even when choice values are not consecutive. The image stays visible when
the encoder focuses the other two rows. A split point in MIDI notes appears
as a note name. Small displays use condensed lettering for long registrations.

Use `bellows` with direction (pull then push), air valve and travel. The arrows
show the direction and the folds reflect the travel setting. Neither measures
real-time pressure. The three controls use the same editor as other sections.

## Analog synth sections

Use `analog` for a full-width strip of two to six knobs and latching buttons.
A two-state control becomes a button. Filter and ADSR sections can set
`rotary_controls` to true to keep the same hardware style beside the plot.

| Diagram | Parameters in binding order |
| --- | --- |
| wave_bank | Frequency, saw enabled, pulse enabled, pulse width, optional triangle enabled |
| wave_lfo | Rate, saw enabled, triangle enabled, square enabled |

The plot combines the enabled shapes with equal weight. It shows a normalized
cycle count and a flat line when all shapes are off. It is a visual guide,
independent of the audio thread. Use short labels on dense strips.

## Console sections

An instrument section may supply a short_title of up to eight bytes for
compact displays. The full title remains available to the host. The following
diagrams use the same section navigation and parameter editor as synth panels.

| Diagram | Control bindings in display order |
| --- | --- |
| drawbars | First stop of a declared bank, then one to three live indicators |
| rockers | Two to four binary switches |
| scanner | Off/V1/V2/V3/C1/C2/C3 selector, upper enable, lower enable |
| rotor | Speed selector with parameter artwork, then one to three dials |
| dials | Two to four continuous controls |

The first stop opens the bank editor. The encoder enters value editing directly
for individual controls. Confirm or cancel returns to the same section and slot.

## Rotary front panels

For a front panel with up to three live dials, follow a plain program
component with one to three distinct knobs. Each knob targets a writable
numeric parameter and uses the page's value format. The encoder opens
the corresponding control. Compact panels show the selected dial's value
in place of its caption. Larger displays show every value beside its label.

```json
{
  "layout": "dashboard",
  "components": [
    { "type": "program" },
    { "type": "knob", "parameter": "volume", "label": "Volume" },
    { "type": "knob", "parameter": "tremolo", "label": "Tremolo" },
    { "type": "knob", "parameter": "speaker", "label": "Speaker" }
  ]
}
```

This layout reserves the lower row for dials. It cannot mix knobs with
indicators, switch banks, drawbars or live program illustrations.
Incompatible parameters fall back to the standard plugin menu.

An optional `"when": {"parameter":"preamp","value":1}` condition on a
knob or a page shortcut compares the live enum value to its numeric ID.
Unconditional knobs remain available across panels. All conditional knobs
use the same selector, with at most three knobs visible at once. The
carousel keeps its current shortcut when other entries appear or disappear.
If the focused item disappears, focus returns to the first visible item.
Conditions affect presentation only. The full Controls list stays available.

Use `"format":"gain_db"` to display a nonnegative linear amplitude
parameter with unit `x` in decibels. Zero displays as Muted. Editing and
automation continue to use the original amplitude value.

## Program portraits

Use a program as the first dashboard component to show the current sound
and open Programs with an encoder press. It replaces the optional drawbar
bank and can precede up to two indicators. Button 1 still opens the menu.
The program browser works independently of the dashboard.

An optional `"illustration_parameter": "register"` on the `program` component
displays the current frame of that control beside the active sound. The
dashboard follows parameter edits, including controller changes. Missing
controls or incompatible frame sets fall back to the program artwork.
The browser always shows each program's own illustration.

For two to four live controls, use `illustration_rows` instead of
`illustration_parameter`. Each row names a distinct control and optionally a
boolean `enabled_by` parameter. A disabled row keeps its number and displays
a dashed line. Small viewports with fewer than six logical pixels per row
and incompatible schemas use the program artwork.

```json
{
  "type": "program",
  "illustration_rows": [
    { "parameter": "osc1_wave", "enabled_by": "osc1_enabled" },
    { "parameter": "osc2_wave", "enabled_by": "osc2_enabled" }
  ]
}
```

A program dashboard can use `{"type":"switch_bank","page":"operators","label":"Ops"}`
in either indicator slot. The page must contain two to eight boolean controls.
The dashboard numbers them in page order and fills each enabled switch.
Pressing the encoder opens the page at the first switch. Compact displays
use a dash for each disabled switch. An incompatible page falls back to the
plugin menu.

```json
{
  "schema_version": 2,
  "plugin_id": "org.example.instrument",
  "home": { "layout": "dashboard", "components": [{ "type": "program" }] },
  "programs": {
    "layout": "vertical",
    "items": [
      { "program": "concert", "illustration": "@grand" }
    ]
  },
  "symbols": [
    { "id": "grand", "small": "<svg viewBox='0 0 16 16'><path d='M1 8L14 1V3L5 8H15V11H1Z M2 11H4V15H2Z M12 11H14V15H12Z'/></svg>" }
  ]
}
```

Each card pairs the catalog name on the left with a drawing on the right.
Items match native program IDs within the host's banks. IDs must be unique.
Extra IDs are harmless and missing drawings fall back to the instrument
symbol. The host supplies names, order, selection and confirmation. Up,
Down and the encoder browse without loading. Confirm loads the selected
program. Omit `programs` for the standard list. Presets remain separate.

An item may add an `address` for instruments with a two-digit program
display. Use two ASCII digits with an optional point following either
digit (`"11"`, `"1.1"`, `"11."`). The dashboard and program card show the
address with the host bank name when space permits. An identical numeric
prefix such as `1-1 ` is omitted from the drawn title. The stored name and
program ID stay intact. Opening the current bank focuses its active sound.

For grouped memories set `patch_buttons` to an integer from 2 through 9
on the vertical browser. An address then contains one uppercase group
letter, one bank digit and a patch number from 1 through the button count.
For example, `A18` selects the eighth button on bank 1 in group A.
The Home and browser show the group and two digits. Wider displays also
show the button row. A matching address prefix is omitted from the title.

```json
{
  "programs": {
    "layout": "vertical",
    "patch_buttons": 8,
    "items": [
      { "program": "brass", "address": "A11", "illustration": "@horn" },
      { "program": "strings", "address": "B11", "illustration": "@strings" }
    ]
  }
}
```

Hold Up or Down to find the preceding or following memory with the same
patch number, wrapping in catalog order within the current host bank.
Short presses still visit every sound. Unnumbered sounds retain ordinary
navigation. Only confirmation loads a program.

## Rendering

The plugin ID must match its manifest. Page and parameter IDs refer to
the runtime schema. The host keeps its page order, parameter order, edit
steps, read-only flags, triggers and undo behavior. Hints cannot hide
parameters or redirect edits. Missing pages use the normal host view.
Extra parameter IDs have no effect when a version lacks that parameter.

| Field | Meaning |
| --- | --- |
| `page`, `title`, `layout` | Required page ID, caption and layout. |
| `layout: "portrait"` | One parameter at a time. Place an illustration beside the label, value and live control. Small screens keep the host detail editor. |
| `layout: "bank"` | Keep responsive host banks and apply labels, widget hints and value formatting. |
| `accent` | Portrait illustration and value role, one of `gold` (default), `cyan`, `red` or `green`. Edit state retains host contrast on monochrome displays. |
| `illustration` | Optional inline SVG string or local symbol reference. Defaults to the plugin's optical symbol. |
| `controls` | Optional list of hints, each with a required `parameter` ID. |
| `label` | Short control caption. |
| `widget` | `knob` or `fader` for existing continuous widgets. Meters, switches, triggers and selectors retain their semantics. |
| `format` | `percent` for a unitless float from 0 to 1. Other domains keep their native units. |
| `decimals` | Display precision from 0 to 6. Mutually exclusive with `format`. |
| `frames` | Up to 16 drawings or symbol references per control. Knobs and faders choose the nearest drawing across their range. A selector uses choice order when each choice has a drawing. Toggles accept two drawings in off/on order. Other cases use the first drawing in the editor. |
| `drawbar` | Group adjacent organ stops into a registration display. |

Concert Grand uses the same page IDs as its sound engine. Its lid angle
selects one of five piano drawings. The degree readout retains the actual
value between drawing changes.

## Optical symbols

Add a `symbols` array at the document root. Each entry needs a unique `id`
and at least one SVG. Use `"illustration": "@tube"` on a page or
`"frames": ["@tube"]` on a control to share a compiled drawing.

```json
{
  "id": "tube",
  "small": "<svg viewBox='0 0 12 12'><path d='M3 1H9V9H3Z M4 9H5V12H4Z M7 9H8V12H7Z'/></svg>",
  "large": "<svg viewBox='0 0 24 24'><path fill-rule='evenodd' d='M6 7Q6 1 12 1Q18 1 18 7V19H6Z M8 7Q8 3 12 3Q16 3 16 7V15H8Z M8 19H10V23H8Z M14 19H16V23H14Z'/></svg>"
}
```

The longest fitted edge in physical pixels selects `small` up to 23 px,
`medium` at 24â€“47 px and `large` from 48 px. Keep the aspect ratio constant.
Missing variants use the nearest available drawing, preferring the simpler
one at a tie. Each supplied SVG counts once toward the 96-drawing limit.
This allows 32 complete optical sets within the document size budget.
References are local to this document.

## Drawbar banks

A page can set `"drawbar_direction": "up"` to place 8 at the top and
0 at the bottom in both the editor and the dashboard. The default is
`"down"`. This changes only the drawing. MIDI mapping, pickup, stop
values and encoder direction remain under host control.

RF-Organ uses four manual banks and a two-stop pedal bank. A page can mix
drawbars with ordinary controls. Each bank needs two to nine entries in
host order, sharing a bank name. Caps accept `brown`, `white` and `black`.

```json
[
  { "parameter": "pedal-drawbar-16", "label": "16'", "drawbar": { "bank": "Pedals", "cap": "brown" } },
  { "parameter": "pedal-drawbar-8", "label": "8'", "drawbar": { "bank": "Pedals", "cap": "white" } }
]
```

Use only `parameter` and optionally `label` alongside `drawbar`. The host
checks for contiguous unitless integers with range 0â€“8 and step 1. A missing,
reordered or incompatible stop falls back to the page layout. Small viewports
keep the focused value. Editing and undo apply to the selected stop alone.

## Loading and fallback

The catalog reads UTF-8 once at load time. It compiles drawings through
the [SMALL symbol renderer](small-surfaces.md) outside the audio callback.
The screen lookup uses the actual edited instance, including an open
effect. A controller receives pixels and host-generated soft-key state.
The document cannot execute code or define input commands.

A document may contain up to 64 KiB, 32 pages, 128 controls per page and
96 SVG drawings overall. Names and IDs must be nonempty, at most 96 UTF-8
bytes and contain no control characters. Duplicate page IDs or duplicate
controls within a page, unsupported versions, unknown fields and invalid
SVG invalidate the document. The plugin remains available with generic
controls. When the file is absent, a Desktop build can supply a copy from
the same optional package roots as the Play symbols. An invalid installed
document never silently selects a bundled alternative.

Restart Desktop after updating the package. Check navigation, editing,
undo, minimum and maximum positions on monochrome and color screens.
Run `cargo test --locked -p rackforge-surface-runtime --lib plugin_interface`
and `cargo test --locked -p rackforge-desktop small_symbols` for host checks.

## Conditional instrument pages and tine pianos

An optional section `when` matches an enum parameter and its numeric value,
just like a menu item. Page counts and navigation include only visible
sections. Put mutually exclusive layouts next to one another and optional
pages last to keep shared pages at stable positions. The selecting control
keeps focus across variants even when its position changes.

The `tine_piano` view binds two portable or three console dials followed by
the panel selector. `hammer` takes hardness, mass and touch. `tonebar` takes
tine mass, sustain, bell and twist. `pickup` takes gap, alignment, pole radius
and model. These drawings illustrate settings, not calibrated geometry.
The `stereo_pulse` view uses enable, speed and depth to illustrate opposing
gain curves. It does not sample the output or run a second audio clock.

## Reed piano and single-control views

The `reed_piano` section takes three controls in rail order. Their normalized
positions drive the miniature knobs. Use `tremolo` for a single depth control.
The two-cycle curve illustrates depth, without implying a measured signal or
a particular LFO frequency. A `crossfade` section binds one blend parameter
and uses the first and last illustration frames from its editor as endpoints.
The marker follows the parameter continuously between those two symbols.

## Oscillator banks and analog contours

An `oscillator_mixer` section binds three switch and level pairs in order.
Its three `illustration_rows` each reference a waveform control with optical
frames and an `enabled_by` switch matching that channel. Muting a source
replaces its waveform with OFF and preserves its level indication. The
bar represents the control setting rather than a measured audio level.

Use `wave_selector` with the waveform selector first, then range, tuning and
an optional tracking switch. A binding can use `choice_labels` in enum order
to abbreviate values on the panel while preserving full editor labels.
An `ads` section expects attack, decay and sustain, with an optional fourth
switch that links release to decay. The trace illustrates the contour
using normalized parameter positions, without sampling the audio engine.

## Six-operator FM panels

An instrument section with `diagram: "fm"` binds six operator switches in
numerical order. The section's `fm` object names the `algorithm` and `feedback`
parameters in `live_parameters` and lists up to 32 `routes` in program order.
Algorithm numbers start at 1. Feedback depth ranges from 0 to 7.

Each route has six `modulators` masks. Bit j of mask i means that operator
j + 1 modulates operator i + 1. Only higher-numbered sources are allowed.
The separate `feedback` pair contains zero-based source and destination
indices and can span a chain. Filled nodes feed the output bus, outlined
nodes modulate another operator, and struck nodes are off. Missing telemetry
falls back to operator controls without guessing the selected route.

## Live instrument feedback

Schema 2 can list up to sixteen distinct public parameter IDs in
`live_parameters`. Use this for a value the instrument changes internally.
For example, RF-Organ declares `"live_parameters": ["rotary-mode"]`.
Its parameter getter reports the engaged cabinet mode after processing
pedal events. Its saved state still contains the program's selected speed.

Desktop resolves these IDs against the loaded schema once. A Session
frame or action guide requests the next sample of the playing instrument.
The audio thread publishes the latest finite values after rendering. The
following display refresh consumes them without sending edits, changing
pickup or showing a control gesture. Unknown IDs are skipped. With no
display requests the audio thread performs no additional parameter reads.

## Instrument actions

Schema 2 accepts up to 32 named actions. A plugin may provide just actions
and use the generic menu. An action refers to a writable public parameter.
The controller can place it on any available physical slot by its stable ID.

```json
{
  "schema_version": 2,
  "plugin_id": "org.example.organ",
  "actions": [
    { "id": "rotary-slow", "label": "Chorale", "parameter": "rotary-mode", "choice": 2, "color": "cyan" },
    { "id": "percussion", "label": "Perc", "parameter": "percussion-enabled", "color": "amber" },
    { "id": "harmonic", "label": "Tone", "parameter": "percussion-harmonic", "choice": 1, "alternate": 0 }
  ]
}
```

An action without a target toggles a boolean. An enum action selects the declared
numeric choice, optionally alternating with a second valid value. The first
choice is the bright state.

For an enum with more than two positions, use an ordered `cycle` instead
of `choice`, `alternate` or `value`. Each step names a distinct public
choice and may override the action color. For example,

```json
{
  "id": "voices", "label": "Voice", "parameter": "allocation-mode",
  "cycle": [
    { "choice": 0, "color": "red" },
    { "choice": 1, "color": "green" },
    { "choice": 2, "color": "violet" }
  ]
}
```

An enum action can add a `capture` list of 1–16 distinct writable integer
parameter IDs. Selecting its primary choice applies the selector and the
snapshot of physical positions in one audio block. Each position maps to
the nearest step of the corresponding range. The alternate choice needs
no snapshot, so a temporary override can always be released.

The guide displays the current choice name and color. The default choice
uses the dim state. A press advances from the value reported by the plugin
and wraps at the last step. Supply 2 to 32 steps. Unknown choices or a
current value outside the cycle leave that physical slot unassigned.

Use `value` for an absolute float or integer target in native units. For instance,
`{"id":"tone-warm","label":"Warm","parameter":"brightness","value":0.30,"color":"amber"}`
sets brightness to 0.30. The guide uses the control's display format, so
a percent control shows 30%. The light tracks the live parameter within
half a step, including edits from knobs, faders and program changes.
Distinct targets more than one step apart can share a parameter. Between
presets all their lights dim. Combining `value` with `choice` or `alternate`
is invalid. Out-of-range targets leave the corresponding slot unbound.

Add `off_value` to turn a numeric target into a switch. For example,
`{"id":"glide","label":"Glide","parameter":"portamento_time","value":50,"off_value":0}`
sets the time to 50 when off. Any other live setting switches to zero on
the next press. The light follows the live state even after a fader edit.
The next activation uses the declared target.

Numeric cycles use `value` in every step, for example
`"cycle":[{"value":0.5},{"value":1},{"value":2}]`. Supply 2 to 32 increasing
values in range. Integer targets must align with the declared grid. Float
stops must be more than one parameter step apart to disambiguate rounding.
Between stops the guide shows the current value in the action's base color.
Pressing advances to the next higher stop and wraps after the last.
Both cycles and switches display confirmed values in the parameter's units.

For a momentary boolean, declare for example
`{"id":"gate","label":"Gate","parameter":"gate","momentary":true}`.
The physical control must report its held state. A press sets the parameter
to true. Release restores false only for gates opened by this connection.
A short pad tap generates a pulse until the next display update.
The guide displays HOLD while idle. This option cannot be combined with
absolute targets, cycles or enum choices.

An action can follow a live enum while retaining a single slot and ID.
Use a `selector` parameter and between one and sixteen distinct cases.
Each case declares a regular action target without an ID.

```json
{
  "id": "tone",
  "selector": "preamp",
  "cases": [
    { "choice": 0, "target": { "label": "Bass Boost", "parameter": "bass-boost", "value": 0.85, "color": "amber" } },
    { "choice": 1, "target": { "label": "Vib Depth", "parameter": "intensity", "value": 0.5, "color": "violet" } }
  ]
}
```

The guide uses the confirmed enum value to resolve the label, lamp and
edit together. Missing or unrecognized values leave that slot unassigned.
Other slots retain their numbers. Cases cannot nest or hold gates across
selector changes. Changing the selector does not write to either target.

Missing values, incompatible types and read-only
parameters yield no binding. RackForge sends edits through the ordinary
parameter path and renders the confirmed state. Keep labels short for
128 × 64 screens. The guide shows the control name, function and state
even on a monochrome display. Colors are hints from the shared palette
in the [controller protocol](small-surfaces.md#instrument-actions-and-feedback).
