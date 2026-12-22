# SMALL interfaces for plugins

Place an optional `metadata/small.json` next to the package parameter
schema. Include the file when packaging the plugin. It applies to
**Play → instrument → Controls** and to effect parameter pages on Desktop.
The existing controller protocol, LITTLE and web UI are unchanged.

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
| `accent` | Portrait illustration and value role, either `gold` (default), `cyan` or `green`. Edit state retains host contrast on monochrome displays. |
| `illustration` | Optional inline SVG string or local symbol reference. Defaults to the plugin's optical symbol. |
| `controls` | Optional list of hints, each with a required `parameter` ID. |
| `label` | Short control caption. |
| `widget` | `knob` or `fader` for existing continuous widgets. Meters, switches, triggers and selectors retain their semantics. |
| `format` | `percent` for a unitless float from 0 to 1. Other domains keep their native units. |
| `decimals` | Display precision from 0 to 6. Mutually exclusive with `format`. |
| `frames` | Up to eight drawings or symbol references for a portrait control. Knobs and faders choose the nearest drawing across their range. A selector uses choice order when each choice has a drawing. Toggles accept two drawings in off/on order. Other cases use the first drawing. |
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
`medium` at 24–47 px and `large` from 48 px. Keep the aspect ratio constant.
Missing variants use the nearest available drawing, preferring the simpler
one at a tie. Each supplied SVG counts once toward the 48-drawing limit.
References are local to this document.

## Drawbar banks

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
checks for contiguous unitless integers with range 0–8 and step 1. A missing,
reordered or incompatible stop falls back to the page layout. Small viewports
keep the focused value. Editing and undo apply to the selected stop alone.

## Loading and fallback

The catalog reads UTF-8 once at load time. It compiles drawings through
the [SMALL symbol renderer](small-surfaces.md) outside the audio callback.
The screen lookup uses the actual edited instance, including an open
effect. A controller receives pixels and host-generated soft-key state.
The document cannot execute code or define input commands.

A document may contain up to 64 KiB, 32 pages, 128 controls per page and
48 SVG drawings overall. Names and IDs must be nonempty, at most 96 UTF-8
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
