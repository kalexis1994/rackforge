# SMALL graphical controller surfaces

SMALL renders RackForge menus on pixel displays. [LITTLE](little-surfaces.md)
remains the character surface. They share a single host-owned `Menu`, including
its focus, drafts, active instance and commands. A turn or press in the Desktop
preview can change the running session. Resizing or changing the palette cannot.

## Try it in Desktop

Open **SMALL** in the local Desktop navigation. The default preview uses
128 × 64 RGB888. Select **Mono · 1 bit** to inspect the same screen at the
KeyLab target size. Other presets include 96 × 32, 160 × 80, 240 × 128 and
320 × 240. Custom dimensions accept 64–1024 pixels across and 32–512 down.

| Gesture | Desktop shortcut | Function |
| --- | --- | --- |
| Drag the dial, scroll over it or use its arrows | Arrow keys | Move focus or adjust a value |
| Press the dial | Enter | Select or commit |
| Press a soft key | 1–4 | Use the legend under the screen |
| Hold a key for 650 ms | Shift + 1–4 | Send its long press |
| Press the fourth key | Escape | Go back or undo an edit |
| Hold the fourth key | Shift + Escape | Return to the active mode through the host |

## Components

Select **Components** in the preview to try a private instrument defined in
[gallery.json](../../crates/rackforge-surface-runtime/src/small/gallery.json).
This menu runs entirely inside the local preview. Its commands never reach
the host, audio engine or a controller. **Pulse** steps through sample output
levels. Press **Back** in Studio to open the example browser. Turn the encoder
to choose a demonstration and press it to enter. The fourth key cancels an
edit. **Reset** in the browser or holding the fourth key anywhere in the
gallery restores the examples. Choose **Session** to return to the live menu.

### MIDI and rack editors

| Component | Session page | Display |
| --- | --- | --- |
| Velocity curve | Settings → MIDI → Velocity | The host curve, selected handle, normalized draft and handle coordinates when space permits |
| Key range | Rack slot low and high keys | A scrolling piano and a fixed strip spanning MIDI 0–127 |
| Keyboard split | Keyboard parts and split editor | Left and right zones with a marker at the first key of the right zone |
| Level | Rack slot level | Vertical fader and percentage |
| Stereo pan | Rack slot pan | Center reference, left/right scale and position |

The curve renderer samples `VelocityCurve::evaluate`. Preview and confirmation
share the same constraints. Coordinates describe the curve handles, including
the floor at input zero. MIDI note-off handling remains with the host.
Rack edits update the rack draft on confirmation. The existing rack save
flow decides when that draft is persisted. In the gallery everything stays
in memory. Short displays prioritize the name and value over the diagram.

The same Rust components render both sources. The plugin schema provides
the parameter type, range, unit, taper and control hint. A linear numeric
parameter defaults to a fader. Logarithmic travel and an explicit knob hint
select a rotary dial. Bipolar ranges start their fill at zero. Boolean,
choice, trigger and meter parameters use a switch, segmented selector,
momentary button and level meter. Read-only controls cannot enter edit mode.

A control bank shows up to four columns and two rows. At 128 × 64 it shows
two controls per bank. At 240 × 128 it fits all six examples. Editing
enlarges the focused control. On the smallest screens the name and value
take priority. Changes to controls outside the visible bank do not invalidate
the retained frame.

The four footer actions form open tabs aligned with the keys beneath the
display. The painter chooses a full or condensed legend with a seven-pixel
icon, or the icon alone when space is limited. The preview receives each
key's RGB light independently of the LCD format.

## Rendering contract

1. The host translates a controller gesture into `Input` and consumes
   `MenuCommand` exactly as it does for LITTLE. A read only projects state.
2. `Menu::render_small_for(viewport)` produces a `SmallScreen`. Its body is a
   list, control panel or message. The list stores the visible rows, absolute focus,
   scroll offset and total. The active marker belongs to the sounding item.
   A repeated song in a setlist uses its entry and part identifiers.
3. `Viewport` sets type scale, margins, visible rows and available columns.
   The compact editor keeps the name and value when the meter cannot fit.
   Four typed `SoftKey` actions carry availability and map to full or short
   legends. Neither the controller nor the UI parses labels to decide actions.
4. `SmallScreen::artwork()` paints roles at native pixel resolution. The
   focus strip and pointer, active square and filled meter segments remain
   distinct in one bit. `Artwork::encode_with` accepts a color palette.
   Monochrome uses the role's ink rule independently of the RGB palette.
5. Keep a `RetainedSurface` per output. Each update compares the visible
   model, including geometry. A different model triggers a repaint. A change
   of format alone reuses the artwork. An unchanged frame keeps its buffer
   and revision. This cache saves painting and encoding work. The host still
   projects its menu on each request.

| Pixel format | Byte order | Bytes at 128 × 64 |
| --- | --- | ---: |
| `Rgb888` | Row-major R, G, B | 24,576 |
| `Rgb565Be` | Row-major, high byte first | 16,384 |
| `MonoPages` | Horizontal runs of 8-pixel vertical pages, top bit at bit 0 | 1,024 |

Unused bits in the last monochrome page are zero. The preview expands the
received pixels one for one and uses CSS for magnification. Text descriptions
and button availability accompany the pixels for accessibility.

## Scope and extension points

The Rust modules live under [surface-runtime/src/small](../../crates/rackforge-surface-runtime/src/small).
Extend page projection for new lists and editors, keep sizing in the viewport,
and add display encodings in the output module. Plugins expose their existing
programs, presets and parameter schemas. The host selects the instance and
handles ranges, trigger actions, read-only values and cancellation.

LIVE, PLAY, effects, the plugin library, parameter pages and the main settings
lists have graphical layouts. Loading, empty collections, confirmations and
other pages use the existing two-line body until they get a dedicated layout.
The bitmap font covers uppercase Latin text, common symbols and selected
accent substitutions. Unsupported glyphs display a question mark.

The local Desktop router exposes `/api/v1/small` for this preview. GET takes
`width`, `height`, `format` (rgb888, rgb565 or mono) and an optional `known`
revision. An unchanged GET with the current revision returns HTTP 204.
POST accepts one JSON gesture and returns a frame. The optional query
flag `gallery=true` selects the isolated gallery for either method. The client serializes
requests and drops queued gestures after a failed exchange to prevent replay.
The router keeps one latest preview frame. Remote Web clients have no route.

The preview leaves `little@1`, plugin ABIs and the hardware drivers intact.
A physical controller still needs a transport and firmware support for its
display geometry, pixel order, refresh limits and input events.

## Verification

```sh
cargo test --locked -p rackforge-surface-runtime
cargo test --locked -p rackforge-desktop small_only
pnpm --dir web exec vitest run src/small
```
