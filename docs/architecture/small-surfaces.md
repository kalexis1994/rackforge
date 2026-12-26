# SMALL graphical controller surfaces

SMALL renders RackForge menus on pixel displays. [LITTLE](little-surfaces.md)
remains the character surface. They share a single host-owned `Menu`, including
its focus, drafts, active instance and commands. A turn or press on the
controller can change the running session.

## Send SMALL to a controller

Start Desktop and connect a compatible controller. The native host starts
one physical session per enabled, trusted SMALL package after installing
the bundled controller and reserving its dedicated ports. Each session
starts in **Session** and retries independently when hardware is absent.
Opening, navigating or reloading the web workspace leaves the link intact.
Desktop ignores the former `data/settings/small-output.json` file, including
saved off states and emulator selections.

Open **Controllers → Package → Display source** to change the view for
one controller. The selection lasts for this Desktop run and survives a
USB reconnect. Changing the view discards pending gestures from the
previous view. The Components gallery isolates display gestures and
example data. Musical inputs and parameter controls remain live.

The Arturia package supports SMALL over the dedicated RackForge SMALL
MIDI pair with firmware 0.0.14 through 0.0.17. The stock profile keeps
LITTLE on its original ports. Close Desktop before using standalone MIDI
diagnostics. Optional panel.txt, surface.txt and pedal.txt overrides can
be placed beside the Desktop executable.

The optional local emulator has its own session. Its driver can connect
to the Arturia lab in **Custom Rust** link mode on loopback port 47861.
Other drivers choose their own emulator transport.

| Controller gesture | Function |
| --- | --- |
| Turn the dial | Move focus or adjust a value |
| Press the dial | Select or commit |
| Press a soft key | Use the legend under the screen |
| Hold a key | Send its long press after the configured threshold |
| Press the fourth key | Go back, clear live peaks or undo an edit |
| Hold the fourth key | Return to the active mode through the host |

## Controller API 1.5

Desktop tracks active package records. It resolves each executable from
the installed package store, reusing the supervisor's trust, integrity and
platform checks. Community drivers remain disabled under the default policy.
A package can declare a dedicated MIDI input so Desktop can wait for it
without repeatedly launching an absent driver. The driver opens the port.

The local catalog returns `display_source` for eligible packages. A same-origin
PUT to `/api/v1/controllers/{controller_id}/display-source` selects one
view by JSON string. This endpoint cannot open or close a driver.
Local diagnostics can enumerate `/api/v1/small/destinations`. The same-origin
WebSocket `/api/v1/small/controller?transport=emulator&source=Session`
accepts an optional `controller` package ID. It only opens emulator sessions.
Closing it releases the emulator.

A process-v1 package can declare a small@1 entry alongside little@1. Its
surfaces.display table gives the width, height, format, maximum frame rate,
four logical soft keys, encoder support, partial updates, RGB lamp count,
parameter polling and an optional dedicated port. The controller adapts
physical gestures and lights. RackForge renders at the negotiated size.
The existing text viewport belongs to LITTLE. See the [Rust contract](../../crates/rackforge-controller-api/src/small.rs).

### Private pipe protocol

1. Desktop launches the package without opening a console. The single
   argument is small-stdio for hardware or small-emulator-stdio for a
   driver declaring emulator = true in its surfaces.display table.
   Both modes use the same trust policy, profile and private pipes.
   A driver without the flag remains eligible for hardware only.
   The driver's first stdout line is a JSON DisplayReady. The host checks
   the ID, layout, dimensions and format against the manifest. The refresh
   rate may be lower than the manifest limit. A driver may set
   parameter_controls to false in DisplayReady to disable polling and
   mapping for a display-only peer. Omitting the field inherits the
   manifest value. A reply cannot enable undeclared controls.
2. Each request starts with a little-endian u32 sequence beginning at 1,
   a one-byte control poll flag, and four RGB888 key colors. Negotiated
   plugin actions add the 32-byte light table described below. Exactly one
   full framebuffer follows in mono_pages, rgb565_be or rgb888. The driver
   owns the physical delta base, compression and LCD transfer.
3. One newline-terminated JSON FrameReply confirms the sequence and returns
   up to 32 gestures and 64 unique parameter changes. The host checks the
   entire batch before dispatch. Only CC 0–119 and pitch bend are accepted.
   Only physical sessions poll auxiliary controls. Each reply including
   its delimiter is bounded to 4096 bytes. Log output belongs on stderr.
4. EOF releases the display. Desktop closes physical pipes at shutdown.
   A stalled driver is reaped. A new session starts with sequence 1 and a
   fresh frame. The first handshake has five seconds and a frame has one.

The Arturia implementation lives in the sibling rfcontroller-arturia-keylab-essential-mk3
repository. The bundled [driver snapshot](../../hardware/keylab-bridge) and
[package manifest](../../hardware/controllers/arturia-keylab-essential-mk3/package/rackforge-controller.toml)
let RackForge build without that checkout. Run python snapshot.py in the
driver repository to verify the snapshot before updating it.

### Instrument actions and feedback

An optional `surfaces.display.mapping.actions` table names a guide button,
up to 32 physical controls with an input ID and short label, and optional
per-plugin arrays of [action IDs](small-plugin-interfaces.md#instrument-actions).
Desktop resolves those IDs against the active PLAY instrument. An unknown
assignment leaves its slot vacant. With no explicit array for an instrument,
the plugin's action order supplies the defaults.

An optional `actions.alternate_plugins` table supplies a second set of IDs
for instruments listed in both `actions.plugins` and `layer.plugins`. Both
banks use the same physical slot count and order. The accepted layer switch
selects the targets, guide title and lights together. Desktop remembers this
choice per connection even while the guide is closed and starts in A on
reconnect. Instruments without a second set keep the same actions in both
layers. The wire format stays the same.

A driver that advertises `plugin_actions = true` in DisplayReady reads 32
extra bytes after every header. A zero byte keeps the usual physical route.
Bits 0–5 select green, cyan, amber, violet, blue, red or white (1–7). Bit 6 indicates
an active function and bit 7 identifies the single focused input. Only slots
declared by the layout may light. The driver owns brightness and calibration.
The original frame remains unchanged on connections without this negotiation.

A physical poll may report a one-shot open_programs flag on release.
This opens the active Play instrument's program browser independently of
its action slots. Repeating the shortcut cancels. Confirmation returns to
the instrument Home or its standard menu. On KeyLab, Prog is reserved for navigation. A held press fires once at
the hold threshold. When the driver advertises program_feedback, bits 1–2
of the frame flags encode off (0), available in Play (1) or browsing (2).
Bit 0 retains its polling flag. Older drivers receive only the polling bit.

The optional FrameReply `actions` array holds up to 32 ordered presses.
A zero from a short guide press switches banks on release. A long press
instead sets `guide_held` on every poll until release. The overlay is
read-only and does not change the underlying navigation stack. The driver
reports the release even if there are no other inputs. The optional
`actions.second_bank` table overrides a prefix of physical slots by plugin ID,
independently of the control layer. An instrument with two banks starts on
bank one. For a single bank, pads start as notes unless the instrument ID
appears in actions.actions_only. Those instruments start with actions enabled
and ignore short Bank taps while retaining hold-to-help. Adding a second
action bank enables switching between the two without introducing notes.
Slots 1–32 refer to enabled entries on that frame.
Only physical polls accept them. Desktop owns the guide per connection and
discards stale actions on changes of source, instrument or mode. A pad's
release follows the owner of its press, including across guide transitions.

A package may describe `layer.guide_groups` using a label, a short prefix
and an ordered list of CCs for each group. These lists describe the full
physical rows, including controls that keep their base assignments.
The layer switch reports `layer_held` during a long press. Only a short
press emits the layer CC, on release. In Play, the guide resolves the
current instrument's assignments, including session overrides, layer
fallbacks and master controls. One list interleaves groups by physical
position, skipping missing positions. Encoder turns and Up/Down navigate
the entire list. The cursor follows incoming control movements without
replaying them. The action guide remains scoped to the current bank.

An optional `positions` array carries up to 16 absolute seven-bit positions
in physical order. It is a snapshot, never a list of MIDI edits. Desktop
only applies positions on an explicit capture action with the correct
count in the base layer.

A control can declare `reports_hold = true` to support momentary actions.
On physical polls the driver sends `held_actions` as a 32-bit unsigned
snapshot with bit 0 for slot 1. Omission means zero. Only enabled slots
declared with this capability can be set. A bit keeps an existing press
alive until release. Only an entry in `actions` can initiate a press.
Drivers clear captured holds on discontinuity. Desktop releases its own
gates on a layer change, guide exit, source change or disconnection.

The optional `mapping.layer` table names an absolute latch CC, a list of
control CCs and ordered lists of parameter IDs per instrument. A list
can cover just the first N controls. It must contain at least one target
and cannot exceed the number of controls. The remaining CCs stay on Base. The
driver sends the latch on the control channel before simultaneous moves.
Desktop compiles these defaults into vacant Fn slots. The user's modifier
takes precedence. Unassigned controls retain their base action. After a
fader moves on another layer the next move follows the configured takeover
policy again. The audio path keeps relative turns and absolute faders separate.

Under `mapping.layer.base_fallbacks`, an instrument ID can supply a list
of entries such as `{ controller = 97, parameter = "env-attack" }`.
The instrument must have an alternate layer and each controller must
belong to that layer's control list. Both the controller and parameter
must be free on the base layer. This restores displaced controls without
changing a learned link or writing into the user's map.

### Playing a MIDI instrument

A driver supporting live performance opts in with `performance_midi = true`
and `parameter_controls = true` in its SMALL display table. The physical
connection polls while attached, across all display views.
The emulator cannot play the instrument. A controller package
can keep its standard musical MIDI port instead by leaving this flag off.
Use one delivery path for each physical note.

The live driver's stdout carries one bounded JSON object per line. A frame
acknowledgement has the usual sequence. Between replies the driver can send
an ordered batch independent of the frame rate.

```json
{"performance":[[144,60,88],[153,36,109],[128,60,0],[137,36,0]],"discontinuity":false}
```

A batch holds up to 128 three-byte messages. Note on, note off, pitch bend,
modulation (CC1) and sustain (CC64) are accepted on all 16 channels. The
whole batch is checked before dispatch. Repeated notes retain their order.
The audio queue receives each event once, with the package source identity.
A discontinuity releases held notes, pedal and wheels before processing new
events. An empty batch is legal only to signal a discontinuity. Disconnect
also releases this session's state.

The KeyLab package preserves keyboard notes on channel 1 and pads on
channel 10. The two wheels retain their MIDI resolutions. A calibrated
pedal.txt next to Desktop enables sustain. Raw mode leaves the jack inactive.
Faders and encoders continue to use the parameter path. The USB driver
reads pending chords in batches of four and requests note edges while
waiting for more display frames.

### Connecting plugin parameters

When Desktop connects, the driver identifies its
controller package and returns normalized MIDI changes. Desktop resolves
the map by package ID for each instrument and Rack slot. Two controllers
can use the same CC with different meanings. Their source IDs isolate
MIDI Learn, parameter pickup and modifier state.

With `parameter_controls = true`, a driver can use ordinary absolute CCs
and pitch bend without any further configuration. The default source ID
is `rackforge.small.<package-id>`. API 1.3 adds an optional mapping table
to adapt an existing MIDI program. A controller with three relative knobs
and one renumbered fader might include this table after its SMALL display.

```toml
[surfaces.display.mapping]
source_name = "Studio Surface"
inherit_controller_links = true
stock_ports = ["Studio Keyboard MIDI"]
relative = [{ controllers = [20, 21, 22], encoding = "binary_offset" }]
legacy_cc = [{ from = 7, to = 23 }]
```

A stable `source_id` in the `rackforge.small.` namespace can preserve an
older identity. Use `legacy_cc` only for saved links from a previous SMALL
program. Every old number must be retired. The driver emits current CCs.
The host rejects conflicting migrations and overlapping encoding groups.

Bindings are resolved in this order for each layer.

1. Session links learned directly on this SMALL source.
2. Session links inherited from the package semantic source when enabled,
   or from the exact stock MIDI port names declared in the table.
3. The player's controller map for the plugin.
4. The controller's semantic defaults.
5. Package layer defaults for vacant inputs and destinations.

Projection and relative encoding are applied in memory. The stored map
and the stock MIDI program remain unchanged. Personal assignments also
take precedence over master level and pan. Parameter messages stay out
of recording and musical MIDI even when unmapped. The gallery never polls
these controls. Detaching the driver releases its active bindings.

The Arturia package retains `rackforge.small.keylab` for existing sessions.
Its SMALL program uses CC 96–104 for relative knobs and 105–113 for faders.
Its dedicated port, stock port aliases and legacy CC translations live
in the package. The emulator runs inside the installed driver. Only the
optional in-process LITTLE fallback uses the driver’s `desktop-compat` feature.

### Desktop build options

Use `dist/windows-x86_64/rackforge.exe` for local Windows testing.
Close Desktop before publishing the next build. Keep the same path and
the adjacent panel, surface, keybed and pedal profiles. The Windows build
script `tools/build-windows-desktop.ps1` already targets that directory
and builds the web assets and embedded driver first. When building with
Cargo directly after a clean checkout, run `pnpm --dir web build` first.
A standalone driver export is only needed for independent distribution.

The default build offers the bundled process package and a stock LITTLE
fallback for installations without a running supervisor. The two Cargo
features are independent.

| Desktop feature | Purpose |
| --- | --- |
| bundled-controller | Include the package template, factory slots and optional embedded executable |
| legacy-little | Link the in-process text adapter for the stock controller |

To build Desktop with only installed process drivers and the declarative
catalog, use the normal platform build environment and run
`cargo build -p rackforge-desktop --no-default-features`. Both SMALL
destinations remain available through installed packages. This build
ignores RACKFORGE_BUNDLED_CONTROLLER_DRIVER.

## Performing in LIVE

Choose Rack, Song or Setlist on the three illustrated tiles. OK opens a
collection. A Song opens its parts. A Setlist puts the playable parts of
its songs in show order, including repeated entries.

Turn the encoder or use Up and Down to preview a selection. Lists stop
at each end and turn off the corresponding key. Back returns one level.
The header follows the confirmed sound as the cursor moves.

- **OPEN** leads to a collection of parts.
- **CUE** previews a rack or part. Press the encoder or GO to request it.
- **ON** identifies the confirmed item or its containing song or setlist.
- **NEXT** previews the item after the cursor when space permits. END
  marks the last item. Moving the cursor never schedules a transition.

On small displays with fewer than 24 body pixels the compact list retains
its active marker. An empty collection leaves only Back illuminated.

### Optional controller mappings for LIVE

A display may opt in with `mapping.actions.live`. The `pads` array
orders the cue selectors by action input ID. The `transport` table
maps other input IDs to `previous`, `next`, `play`, `stop`, `tap` or
`capture`. IDs must be unique and declared in `actions.controls`.
The host resolves the current window from the same projection as the
display. Pressing an unlit, reserved pad consumes the note pair. This
uses action color byte 8 (off) only on opted-in layouts. Zero retains
the driver's usual MIDI behavior. Held Bank displays the current group.

Use absolute CCs for `levels` and relative CCs for `pans`. Part selects
the second group of each array. Changes affect the staged mixer's main
sends until the rack is replaced. Each connection picks up the current
level independently. Explicit links to staged voices override the mixer.
Transport state is sampled asynchronously, with one outstanding request
per display. The sequencer owns capture, tempo and transport state.

## Components

Select **Components** as the display source to try a private instrument defined in
[gallery.json](../../crates/rackforge-surface-runtime/src/small/gallery.json).
The gallery uses private example values for the dial and soft keys. **Pulse** steps through sample output
levels. Press **Back** in Studio to open the example browser. Turn the encoder
to choose a demonstration and press it to enter. The fourth key cancels an
edit. **Reset** in the browser or holding the fourth key anywhere in the
gallery restores the examples. Choose **Session** to return to the live menu.

### Master FX

Choose **Components** for an isolated demonstration with synthetic meters.
Choose **Master FX** for the local Desktop stereo output. The insert follows
the PLAY chain and trim or the LIVE rack mix, before master gain and balance.
All three processors start bypassed. Settings stay active when switching
views and reset when the audio stream restarts. They are temporary and
independent of plugin presets and saved racks.

Turn the dial to choose a parameter, press to edit, then turn for coarse
steps or use **-** and **+** for fine adjustment. Press again to accept or
use **Undo** to restore the starting value. Edits to enabled stages are
audible immediately. The DSP crossfades changes over 10 ms.

| View | Key 1 | Key 2 | Dial |
| --- | --- | --- | --- |
| Parametric EQ | Toggle EQ | Cycle four bell bands | Gain, center frequency, Q |
| Resonant filter | Toggle filter | Low pass, high pass, band pass, notch | Cutoff, Q |
| Compressor | Toggle stereo compression | Edit | Threshold, ratio, attack, release, knee, makeup |
| Spectrum | Hold or resume | Clear held peaks | Move the frequency cursor, press to freeze |

**View** advances to the next page. **Dry** bypasses all three processors
and preserves the settings. In the gallery **Back** returns to the browser.
The EQ and filter plots show each stage's configured response, including when
bypassed. The compressor dot shows the input peak and current gain reduction.
The spectrum samples the recorder after output gain and ceiling. A Hann window
and a complex FFT yield the stronger stereo level in each of 64 logarithmic
bands. The readout is a band center and a peak in dBFS. Narrow screens group
adjacent bands while the highlighted bar shows the exact cursor band.
Held peaks cover sampled windows and persist until cleared. The FFT runs
only when the spectrum is visible and unfrozen, outside the audio callback.

### Pattern editors

Choose **Components** and open **Steps**, **Piano roll**, **Note velocity**
or **Automation**. All four examples share one private phrase. Hold the
fourth key to restore it. Choose **Patterns** for the Desktop library. Open
an existing pattern or select **New pattern** for a 16-step draft.

Turn the encoder to move by sixteenths. The header shows the one-based step
and the selected value. A narrow display shows eight steps, a 128 × 64
display shows sixteen and wide displays can show thirty-two. The window
follows the cursor. Each note keeps its original tick within that step.

| View | Encoder press or key 1 |
| --- | --- |
| Steps | Add a note or cut the selected note |
| Piano roll | Insert or transpose a note by semitones |
| Velocity | Insert or adjust a note from 1 to 127 |
| Automation | Set or adjust a parameter point on the selected note |

Key 2 opens **Tools**. Add a note to build a chord and use **Next note** to
cycle through the notes in one step. Duration changes in 60-tick increments
at 960 ticks per beat. Chance controls the note probability. Undo and Redo
cover up to sixteen completed edits. Key 3 changes the view without moving
the cursor. While adjusting a value, turn or use keys 2 and 3, press to
accept, or use key 4 to restore the exact previous note.

Automation uses the active instrument's writable, automatable numeric
parameters at the time the draft opens. Choose **Parameter** in Tools.
The graph displays normalized control travel, including logarithmic tapers.
Choose **Shape** to preview a hold, linear ramp or smooth transition.
**Fill curve** writes the interpolated values to intervening note starts,
once per onset, preserving existing points. The operation fails as a unit
if a note would exceed the lock limit. The engine plays parameter locks
on note-on events. Only the resulting values persist in a pattern.
A rest produces no parameter change. Without a compatible instrument
the editor leaves existing locks intact and disables point entry.

In Patterns, press **Back** to leave. A changed draft offers Save and
Discard. Back in that dialog resumes editing. Saving compares the original
pattern with the current library entry, then uses the normal revision-checked
performance edit. A conflict or failed save keeps the draft open. Reload
the saved pattern into the session grid to play it. Editing and saving
do not launch or replace a playing clip.

### Composition tools

From **Patterns**, open a pattern, select a step and press key 2 for Tools.
The component browser also offers each tool in a separate, silent example.
Turn the encoder to adjust the highlighted setting. Press it or use keys 2
and 3 to cycle through settings. Key 1 applies the preview to the draft as
a single undoable edit. Key 4 cancels. Use Back from the editor to save.

| Tool | Preview and result |
| --- | --- |
| Chord | The keyboard marks the sounding pitches. Select the chord type, root, inversion, length in sixteenths and velocity. |
| Arpeggio | The pitch contour and gate strip follow the selected order, rate and gate. Choose a root, chord type, one to three octaves, length and velocity. |
| Euclidean | Distribute hits evenly across up to 32 sixteenths. Shift rotates the rhythm clockwise. The strip also shows the sequence when the wheel cannot fit. |
| Swing | Compare straight and delayed positions. Turn the dial or use keys 2 and 3 to adjust the second sixteenth of each pair from 50 to 75 percent. |

Chord and Arpeggio support major, minor, major seventh, minor seventh,
dominant seventh, suspended second and fourth, diminished, augmented and
added ninth chords. Arpeggio defaults to **Step** when the selected onset
contains several different pitches on the same channel. It uses those
intervals as a source. The up-down orders play each turning point once.
Rates range from eighth notes to thirty-seconds and include triplets.

Generators start on the selected note's original tick and channel or on
the selected grid step on channel 1 when empty. Length is limited by the
end of the pattern. Existing notes, including locks and timing, remain
intact. New notes that would overlap a note of the same pitch and channel
are skipped. If every note is occupied, pitches exceed the MIDI range or
the pattern would exceed its note limit, Apply is disabled. Swing changes
the pattern-wide setting. The sequencer applies it at playback.

### Clip launcher and transport

Open **Components**, press **Back** in Studio and select **Clips** to rehearse
with eight silent lanes. The gallery uses a private clock. Desktop calls
`ComponentGallery::advance_to` before each input and frame. Pausing freezes
the current beat and pending launches until playback resumes.

**Live clips** controls the Desktop sequencer. Load patterns in the session
grid or through a song part. The launcher reads the host clock and the four
variation slots on each lane. The position shows bar and beat starting at
one. The progress strip advances through the bar. Wide screens also show
the time signature and lane status. Smaller screens scroll around the
selected lane. A triangle means playing, an hourglass means queued, a solid
square means stopping and M means muted.

| Gesture | Lanes | Variations A-D | Tempo |
| --- | --- | --- | --- |
| Turn | Select a lane | Browse slots | Adjust by 1 BPM |
| Press | Open variations | Launch selected slot | Apply |
| Key 1 | Play or pause transport | Launch selected slot | Apply |
| Key 2 | Toggle lane mute | Stop this lane | Decrease by 0.1 BPM |
| Key 3 | Open tempo | Cycle Bar, Beat and Now | Increase by 0.1 BPM |
| Key 4 | Open variations in Live clips or leave the example | Return to lanes | Discard |

The outlined pad is the browsing cursor. The filled pad marks the host's
active slot, including a queued destination before it starts. Empty slots
cannot launch. Browsing leaves the capture focus untouched. The host schedules
launches and stops against its clock. Pausing preserves the position.
Changing tabs leaves playback running. The tempo ruler edits a draft from
20 to 400 BPM while the header continues to show the host tempo.

### Mixer

Choose **Components**, press **Back** in Studio and open **Mixer** to try six
simulated channels without producing audio. The gallery derives its rhythmic
levels from elapsed time so changing the display cannot restart the signals.

Choose **Live mixer** to mix the current LIVE rack in Desktop. Each channel
controls one stereo send to the main output. The meters read that send after
level and pan, before the master. Changes affect audio immediately and remain
in effect when leaving SMALL. Reloading the rack restores its saved settings.
No edits are written to the rack or applied to inter-slot connections.

| Gesture | Browse | Edit |
| --- | --- | --- |
| Turn the encoder | Select a channel across banks | Adjust by one percentage point |
| Press the encoder | Edit the fader | Accept |
| Key 1 | Toggle mute | Accept |
| Key 2 | Toggle solo | Decrease |
| Key 3 | Edit pan | Increase |
| Key 4 | Clear held peaks in Live mixer or leave the gallery example | Restore the exact starting value |

Multiple channels can be soloed together. Mute takes priority. A dash marks
channels excluded by solo. At 128 × 64 the bank fits four strips and at
240 × 128 it fits six. Short screens use one channel with horizontal meters.
Editing expands the selected channel. Resizing preserves focus and edits.

The live meters track stereo RMS with a 300 ms smoothing time. Independent
sample peaks hold for 900 ms and then fall by 20 dB per second. The scale
runs from -60 to 0 dBFS with extra space above -24 dBFS. A distinct cap marks
samples at or above full scale even on one-bit displays.

Desktop attaches the sends before staging the rack. Each send reads level
and pan together once per audio block and ramps gain over 5 ms. The audio
thread publishes levels through atomics without allocating or locking.
Metering stops about 600 ms after polling stops. The mix remains active.

### Alerts and loading

Open **Unsaved**, **Delete**, **Error** or **Spinner** from the component
browser. The gallery simulates the choices locally. No files, settings or
sample racks change. Confirming Save or Delete shows the success alert.
Retry opens the checking spinner. Use Back to leave the example.

Session projects the same confirmation state as the host. The encoder or
keys 2 and 3 select an option. Press the encoder or key 1 to execute the
highlighted action. Key 4 leaves the dialog. The primary tab follows the
selection. Delete inherits the host's initial Delete selection. Installation
defaults to Cancel. A result offers Retry only when the host can retry it.
Narrow displays show the selected action between arrows. Short ones move
the question into the header. Alerts and loaders retain their headings
during controller movement.

The display samples `SmallScreen::set_animation_time` using elapsed monotonic
time. A loading indicator cycles through twelve 80 ms steps. The length and
weight of the moving spokes also convey rotation in monochrome. Sampling
leaves menu state, commands and LITTLE animation untouched. The Desktop
transport reports `animated` for loading screens, running transports and active mixers so the
preview can poll faster. Only the gallery mixer synthesizes levels. The spinner is indeterminate. Back on
the update screen leaves that page while the update continues.

### Text and password entry

Open **Text** or **Password** in the component browser to rehearse editing.
The examples discard the draft on exit. Use sample characters in the gallery.
Session uses the host's name editors for racks, slots, songs, parts, setlists,
presets and programs. Secured Wi-Fi networks use the password editor.

| Gesture | While editing |
| --- | --- |
| Turn the encoder or tap 2 / 3 | Cycle the active character |
| Hold 2 / 3 | Move the cursor left or right, extending the draft at the end |
| Hold 1 | Delete the current character |
| Press the encoder or tap 1 | Commit through the host |
| Tap 4 | Cancel the edit |

The header counts the cursor position against the field limit. The text strip
scrolls to keep the cursor in view. A small tray represents a blank space.
Taller displays show the neighboring choices for names. Passwords use the
full printable ASCII range with distinct lowercase glyphs. Only the current
character reaches the password painter. The accessible description and debug
output omit that character. In Desktop Session the host masks it again after
1.5 seconds without input. The preview pixels can show it during this interval.

### Section and control headers

Desktop controller displays share one header row. The left 42% shows the
section and position, or the RackForge logo on Home. Moving a linked control
temporarily replaces only this context. The filled right side identifies
what will play, independent of the page or the highlighted carousel item.
Play shows the plugin and program or session preset with a fixed P. Live
shows the current rack or song and part with a fixed L. Idle uses a dash. The
component gallery reads the same status without forwarding its gestures.
A long plugin name can use its short name. Overflowing text moves back and
forth at 20 logical pixels per second with a 1.2 second pause at each end.
The motion restarts when the sound changes. The body and soft keys keep
their full layout. Standalone screens without session data keep the
full-width section header.

Desktop uses the same 1.5 second deadline for SMALL and LITTLE. Session,
Live mixer, Live clips, Patterns and Master FX share the most recent touch.
Modal dialogs and loaders retain their own headings. The master volume
and pan report their positions directly.

The bar shows the current position as a square and a pending pickup point as
a T-shaped mark. The arrow indicates which way to move when both readings fit.
The mark disappears when the link engages. The audio thread publishes both
normalized positions in one additional atomic word with the existing touch.
This preserves custom ranges and inverted faders even if the displayed values
are rounded. The link still makes every takeover decision.

Open **Pickup** to try a local fader starting at 20% with the parameter at
65%. Turn the dial to reach the mark and keep turning to move the parameter.
**Reset** separates the fader from the current parameter again. This example
keeps the bar visible while the live session restores the page header.

### Synthesis and program editing

From the example browser select **Envelope** to move between attack, decay,
sustain and release. Press the encoder to adjust one stage. **Waveform**
opens the same choice used by Studio's Wave control. Both keep their values
when moving between examples. Undo discards the edit in progress.

SMALL uses the parameter schema and the resolved program editor tree. The
host still owns preview commands, restoring a cancelled preview and saving
a draft. Program sections show fields and child pages in host order. Sound
lists mark the current choice separately from the browsing cursor.

- The envelope matches a full set of numeric `attack`, `decay`, `sustain`
  and `release` fields on one page with the same dot-separated prefix.
  Times accept `s` or `ms`. Sustain accepts a fraction, `x`, or `%`.
  Inherited stages use dotted guides. The drawing compresses time with a
  square root and reserves a sustain plateau for legibility. Its timing is
  schematic. Read the exact value next to the stage name.
- The waveform selector recognizes `wave`, `waveform` and `shape` identifiers
  whose choices all identify sine, sawtooth, square or triangle waves.
  These are static shape previews. They do not sample plugin audio.
- Unknown groups and choice sets retain their standard controls. No new
  plugin ABI, layout file or audio thread callback is required.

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
two controls per bank. At 240 × 128 it fits all six Studio controls. Editing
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
   home screen, list, control panel, mixer bank, master effects, clip launcher,
   pattern, text field, modal, loader or message.
   The list stores the visible rows, absolute focus,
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

Unused bits in the last monochrome page are zero. Text descriptions
and button availability accompany the pixels for accessibility.

### Optical symbols

The Home projection keeps the menu cursor and changes the direction of the
middle soft keys when the tiles stack vertically. LIVE, PLAY and SETTINGS
each have three SVG drawings under `crates/rackforge-surface-runtime/src/small/symbols`.
The RF mark uses three aligned layers in the same directory. The diagonal,
bowl and arm draw in that order with palette roles supplied by SMALL.

`rackforge_ui::symbols::VectorSymbol` compiles filled paths once. Supply a
`SymbolSources` with optional small, medium and large drawings of the same
aspect ratio. The internal SVG profile accepts an origin-based viewBox and
direct path children with d and optional fill-rule (nonzero or evenodd).
Outline strokes before export. No text, embedded images or external resources
are needed. Each file has a 64 KiB limit and a budget of 2048 simplified path
commands. A malformed supplied file returns an error. An empty set uses the
generic plug. Plugin manifests are unchanged.

`rasterize_in` measures the longest fitted side in physical pixels after
layout scaling. Small covers up to 23 px, Medium covers 24–47 px and Large
starts at 48 px. Missing drawings use the nearest available tier with ties
going to the simpler drawing. At 128 × 64, tiles request 20 × 20 and the mark
requests 23 × 10. Each symbol retains four recent masks across palette and
focus changes. Color outputs blend contour coverage with the caller's
palette. Mono uses an independent threshold of 128. Below 16 pixels on the
shorter side, hard sampling keeps neighboring strokes distinct.

### Play carousel

The hardware Play page uses the same cursor, wrap behavior and confirmation
commands as LITTLE. The highlighted tile is the selection. A triangle beside
the caption identifies the instrument on stage. Effects occupies the last
slot even with no instruments installed. In that case both arrows are dark.
Short screens put the caption beside the drawing. Wider layouts preview
the previous and next drawings when they fit and lead to different entries.

Plugins may include any combination of the following files in the archive.

```text
branding/symbol-small.svg
branding/symbol-medium.svg
branding/symbol-large.svg
```

The SVG profile and optical thresholds above apply. The existing PNG assets
retain their original roles. Desktop reads the fixed paths inside the package
at catalog load. The menu shares compiled symbols and their cached masks.
Rendering never opens files or calls a plugin. Absent or unusable artwork
falls back to the generic plug without preventing the plugin from loading.

To supply art for previously installed releases, a Desktop build can set
`RACKFORGE_BUNDLED_PLUGIN_SYMBOLS` to a platform path list of package roots
containing `rackforge-plugin.toml` and `branding/`. The build embeds the
drawings and optional SMALL interface keyed by exact manifest ID. A usable symbol from the installed
package always takes precedence. Without this optional list no external
plugin repositories are required.

### Plugin control pages

Desktop reads an optional [SMALL interface](small-plugin-interfaces.md)
from `metadata/small.json`. The plugin supplies presentation hints for
existing parameter pages. RackForge owns the active instance, parameter
mapping, editor, soft keys and persistent sound header.

## Scope and extension points

The Rust modules live under [surface-runtime/src/small](../../crates/rackforge-surface-runtime/src/small).
Extend page projection for new lists and editors, keep sizing in the viewport,
and add display encodings in the output module. Plugins expose their existing
programs, presets and parameter schemas. The host selects the instance and
handles ranges, trigger actions, read-only values and cancellation.

LIVE, PLAY, effects, the plugin library, parameter pages and the main settings
lists have graphical layouts. Program and performance decisions, updates,
plugin loading, preset saves, audio changes and Wi-Fi operations use the
status components. Empty collections and other pages retain a two-line fallback.
Labels use uppercase Latin text with selected accent substitutions. The
password wheel preserves case. Unsupported glyphs display a question mark.

The local Desktop router exposes `/api/v1/small` for local diagnostics. GET takes
`width`, `height`, `format` (rgb888, rgb565 or mono) and an optional `known`
revision. An unchanged GET with the current revision returns HTTP 204.
POST accepts one JSON gesture and returns a frame. The optional query
flags `gallery=true`, `mixer=true`, `clips=true`, `patterns=true` and `effects=true`
select the isolated gallery, live mixer, live clip launcher, pattern library
or master effects. They are mutually exclusive. The client serializes
requests and drops queued gestures after a failed exchange to prevent replay.
The router keeps one latest preview frame. Remote Web clients have no route.

The output leaves `little@1`, plugin ABIs and the hardware drivers intact.
A physical controller still needs a transport and firmware support for its
display geometry, pixel order, refresh limits and input events.

## Verification

```sh
cargo test --locked -p rackforge-dsp
cargo test --locked -p rackforge-surface-runtime
cargo test --locked -p rackforge-desktop small_
pnpm --dir web exec vitest run src/small
```
