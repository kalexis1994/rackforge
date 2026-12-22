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
| `illustration` | Optional inline SVG string using the SMALL symbol subset. Defaults to the plugin's optical symbol. |
| `controls` | Optional list of hints, each with a required `parameter` ID. |
| `label` | Short control caption. |
| `widget` | `knob` or `fader` for existing continuous widgets. Meters, switches, triggers and selectors retain their semantics. |
| `format` | `percent` for a unitless float from 0 to 1. Other domains keep their native units. |
| `decimals` | Display precision from 0 to 6. Mutually exclusive with `format`. |
| `frames` | Up to eight inline SVG strings for a portrait control. The normalized knob or fader position chooses the nearest drawing, from minimum to maximum. Other widgets use the first drawing. |

Concert Grand uses the same page IDs as its sound engine. Its lid angle
selects one of five piano drawings. The degree readout retains the actual
value between drawing changes.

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
