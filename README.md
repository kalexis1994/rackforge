# RackForge

<p align="center">
  <img src="assets/brand/rackforge-logo.svg" width="360" alt="RackForge logo" />
</p>

<p align="center">
  <strong>Turn a computer, phone, or Raspberry Pi into a playable musical instrument.</strong>
</p>

<p align="center">
  <a href="https://kalexis1994.github.io/rackforge/"><strong>▶ TRY RACKFORGE WEB</strong></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/kalexis1994/rackforge/releases/latest"><strong>DOWNLOAD THE LATEST RELEASE</strong></a>
</p>

RackForge is a cross-platform instrument and live-performance host. Connect a
MIDI keyboard, choose an instrument, combine sounds into Racks, organize a show
into Songs and Setlists, and play without building a DAW session first.

RackForge uses the same musical model on Windows, Linux, Android, and
Raspberry Pi. Portable `.rfplugin` instruments bring their sound and interface
with them, while RackForge owns the audio, MIDI, routing, presets, and live
performance workflow.

> RackForge `v0.1.x` is a public preview. It is ready to explore and play, but
> native packages are not yet production-signed.

## Try it first

The fastest way to understand RackForge is to play it:

### [Open RackForge Web →](https://kalexis1994.github.io/rackforge/)

It runs locally inside the browser. There is no account, installer, or remote
audio server, and the instruments and performances you save remain in that
browser.

To hear your first sound:

1. Open RackForge Web and click or tap once to enable browser audio.
2. Open **Touch Controller** and play the on-screen keyboard or pads.
3. Open **PLAY** to choose an included instrument such as Concert Grand or
   RF-Tines and select a program.
4. Optionally connect a USB MIDI keyboard and allow MIDI access when asked.

When your browser supports Web MIDI, allow MIDI access to play from a connected
keyboard. The on-screen controller works without MIDI hardware.

You can install the Web edition from the browser menu and open it like an app.
It continues to work offline after its files have been cached. Browser audio is
excellent for exploring RackForge; use a native edition when you need the
lowest latency or a dedicated audio interface on stage.

## Find your way around RackForge

RackForge separates playing, performance design, and system configuration so
each screen has a clear job.

| Area | What it is for |
| --- | --- |
| **Home** | See what is ready and jump directly into an installed instrument. |
| **PLAY** | Choose one instrument, browse its programs, and play it immediately. |
| **LIVE** | Perform with Racks, Songs, Song Parts, and Setlists. |
| **Touch Controller** | Play a keyboard or pad grid from a mouse or touchscreen. |
| **Plugin Manager** | Install, activate, configure, or remove instruments. |
| **Audio & MIDI** | Select interfaces, decide which MIDI inputs RackForge may use, and correct each keyboard's velocity. |
| **Settings** | Configure the features available on the current device. |

The interface adapts to the screen instead of changing the workflow. On a
phone it prioritizes touch and stage controls; on a desktop it keeps navigation,
editors, plugins, and the resizable Touch Controller visible together.

## From an instrument to a complete show

RackForge uses a small set of musical building blocks:

```text
Instrument → Rack → Song Part → Song → Setlist
```

- An **Instrument** is a plugin you can play, such as Concert Grand or RF-106.
- A **Rack** layers and routes one or more instruments. It can include MIDI
  channel maps, key ranges, transposition, and velocity shaping.
- A **Song Part** is the playable graph for one section of a song. It may use
  instruments directly, complete Racks, or both at the same time.
- A **Song** orders its parts so you can move from intro to verse, chorus, solo,
  or any structure you choose.
- A **Setlist** orders Songs for a rehearsal or performance.

Use **PLAY** when you want one sound quickly. Use **LIVE** when the arrangement
itself matters. RackForge keeps instrument state separate from the performance
graph, so changing stage routing does not rewrite the plugin.

## Native releases

Each native release includes the Standard bundle of instruments and effects.
The release notes list the packages and versions. Install additional
`.rfplugin` packages through **Plugin Manager**.
[Latest release](https://github.com/kalexis1994/rackforge/releases/latest)

In the browser demo, install RF-Soundfonts through **Plugin Manager** when
you want to use the sampled piano or import your own banks.
[RF-Soundfonts download](https://github.com/kalexis1994/rackforge-plugin-rf-soundfonts/releases/latest/download/RF-Soundfonts.rfplugin)

## Instruments and portable plugins

Standard builds include:

- **Concert Grand**, a physically modelled acoustic piano.
- **RF-106**, a portable virtual-analog synthesizer with its own PLAY interface
  and RackForge parameter mapping.
- **RF-5**, a five-voice programmable polyphonic synthesizer.
- **RF-7**, a six-operator FM instrument with a voice editor and cartridge reader.
- **RF-8**, an eight-voice synthesizer inspired by the Roland Jupiter-8, with
  two oscillators per voice, 96 programs and a clocked arpeggiator.
- **RF-FM1**, an FM-1 emulator with Felucca 1.8.5 and support for local firmware.
  It uses native builds on Windows Desktop and Raspberry Pi and WebAssembly
  on other targets, including the browser demo.
- **RF-D**, a virtual-analog synthesizer inspired by the Minimoog Model D,
  with three oscillators, mono and poly modes, and 40 factory programs.
- **RF-Organ**, a physically modelled tonewheel organ: two drawbar manuals and
  a pedal clavier played from one MIDI bus, percussion, scanner vibrato and an
  integrated rotary speaker.
- **RF-Tines**, a physically modelled 73-key electric piano with playable and
  physical voicing panels, factory programs and portable program files.
  It was called RF-73 until version 0.2.0. The rename changed its plugin
  identity to `org.rackforge.rftines`, so a RackForge installation that still
  holds RF-73 treats RF-Tines as a separate instrument: sessions, presets and
  `.rf73` program files saved under the old identity do not carry over, and
  the old package stays installed until it is removed in Plugin Manager.
- **RF-EPiano**, a reed electric piano inspired by the Wurlitzer 200A, with
  tremolo and a modelled speaker cabinet.
- **RF-Musette**, a physically modelled piano accordion: every reed a
  self-oscillating free reed under one bellows, the treble's 14 registers and
  the Stradella or free bass, the bellows played by the wheel or Expression
  or each key's touch, and its registers on a controller's pads.
- **RF-Soundfonts**, a sample-based instrument with the YDP Grand Piano
  factory bank and support for importing your own libraries.

Concert Grand opens in PLAY on Concert 275 with [RF-Reverb](https://github.com/kalexis1994/rackforge-plugin-rf-reverb) set to Warm Hall. Saved chains take precedence. Other bundled effects include [RF-Comp](https://github.com/kalexis1994/rackforge-plugin-rf-comp),
[RF-EQ](https://github.com/kalexis1994/rackforge-plugin-rf-eq) and
[RF-Limiter](https://github.com/kalexis1994/rackforge-plugin-rf-limiter)

Instrument repositories and guides:

- [Concert Grand source and releases](https://github.com/kalexis1994/rackforge-plugin-concert-grand)
- [RF-106 source and releases](https://github.com/kalexis1994/rackforge-plugin-rf-106)
- [RF-5 source and releases](https://github.com/kalexis1994/rackforge-plugin-rf-5)
- [RF-7 source and releases](https://github.com/kalexis1994/RF-7)
- [RF-8 source and releases](https://github.com/kalexis1994/RF-8)
- [RF-FM1 source and releases](https://github.com/kalexis1994/RF-FM1)
- [RF-D source and releases](https://github.com/kalexis1994/rackforge-plugin-rf-d)
- [RF-Organ source and releases](https://github.com/kalexis1994/RF-Organ)
- [RF-Tines source and releases](https://github.com/kalexis1994/RF-Tines)
- [RF-EPiano source and releases](https://github.com/kalexis1994/rackforge-plugin-rf-epiano)
- [RF-Musette source and releases](https://github.com/kalexis1994/RF-Musette)
- [RF-Soundfonts source and releases](https://github.com/kalexis1994/rackforge-plugin-rf-soundfonts)

### RF - Concert Grand

Concert Grand computes each note from the hammer, strings and soundboard.
Choose a program to play different piano scales, then adjust the lid and
microphone positions to change the perspective.
[Concert Grand player guide](https://github.com/kalexis1994/rackforge-plugin-concert-grand#readme)

A portable `.rfplugin` can carry its engine, Web interface, programs, artwork,
and resources in one package. Install it from **Plugin Manager** and RackForge
will validate it before activation. Compatible portable packages can be moved
between the native platforms without creating a platform-specific preset.

## Choose where to play

| Platform | Best for | Audio and MIDI |
| --- | --- | --- |
| **Web** | Trying RackForge instantly or controlling a remote setup | Browser audio, Touch Controller, and Web MIDI where supported |
| **Windows x86-64** | Creating instruments, Racks, Songs, and Setlists | WASAPI, ASIO, and Windows MIDI |
| **Android ARM64** | A compact touchscreen instrument | Low-latency native audio and USB MIDI/audio |
| **Raspberry Pi OS ARM64** | A dedicated instrument that starts at boot | ALSA, USB MIDI, Web control, and system services |
| **Linux x86-64** | A PC-based headless or Web-controlled instrument | ALSA, Linux MIDI, Web control, and system services |
| **Linux desktop (Flatpak)** | The desktop app on a Linux computer that is used for other things too | PipeWire or PulseAudio, ALSA MIDI, and the same window as on Windows |
| **Windows VST3 x86-64** | Opening RackForge as an instrument inside a DAW | DAW-provided MIDI, timing, state, and stereo audio |

Native packages are available from the
[latest RackForge release](https://github.com/kalexis1994/rackforge/releases/latest).

## Install a native edition

### Windows

1. Download
   [`RackForge-Windows-x86_64.exe`](https://github.com/kalexis1994/rackforge/releases/latest/download/RackForge-Windows-x86_64.exe).
2. Run it and choose where RackForge should store its plugins, performances,
   and settings.
3. Open **Audio & MIDI**, enable the controller you want to use, and select an
   audio output.
4. Open **PLAY** and start with Concert Grand or RF-106.

Windows builds are currently unsigned, so Windows may ask you to confirm that
you trust the application. The [Desktop guide](apps/rackforge-desktop/README.md)
covers ASIO, portable mode, and troubleshooting.

### Android

1. Download
   [`RackForge-Android-arm64.apk`](https://github.com/kalexis1994/rackforge/releases/latest/download/RackForge-Android-arm64.apk).
2. Allow installation from your browser or file manager and install the APK.
3. Connect a MIDI controller and, optionally, a class-compliant USB audio
   interface through a powered hub.
4. Select the devices in **Audio & MIDI** and play.

The preview APK is ARM64 and debug-signed. The phone speaker is enough for a
first test; an external interface generally provides the best stage latency.
See the [Android guide](apps/rackforge-android/README.md).

### Raspberry Pi in one command

Use a Raspberry Pi 4 or 5 with the 64-bit edition of Raspberry Pi OS Lite. Run
this as the regular user that will run RackForge, not with `sudo`:

```bash
bash -o pipefail -c 'curl -fsSL https://raw.githubusercontent.com/kalexis1994/rackforge/main/platforms/raspberry-pi/install-release.sh | bash'
```

The installer verifies the architecture and release checksum, preserves the
previous installation for rollback, installs the Web interface and boot
services, and enables the bundled instruments. When it finishes, open:

```text
http://RASPBERRY_PI_ADDRESS:8787
```

from a phone, tablet, or computer on the same network. The
[Raspberry Pi guide](platforms/raspberry-pi/README.md) covers audio setup,
service management, and diagnostics.

<details>
<summary><strong>Review, pin, or customize the Raspberry Pi installation</strong></summary>

Download and inspect the installer before running it:

```bash
curl -fL https://raw.githubusercontent.com/kalexis1994/rackforge/main/platforms/raspberry-pi/install-release.sh -o install-rackforge.sh
less install-rackforge.sh
bash install-rackforge.sh
```

Install a specific release or enable the optional reversible appliance
optimizations:

```bash
RACKFORGE_VERSION=v0.1.36 bash install-rackforge.sh
RACKFORGE_OPTIMIZE=1 bash install-rackforge.sh
```

The installer detects the current user and never assumes a fixed username.
Advanced installations may set `RACKFORGE_ROOT`.

</details>

### Linux x86-64

1. Download
   [`RackForge-Linux-x86_64.tar.gz`](https://github.com/kalexis1994/rackforge/releases/latest/download/RackForge-Linux-x86_64.tar.gz).
2. Extract it and enter the `rackforge` directory.
3. Run `bash platforms/linux-x86_64/install.sh` as the ordinary user who will
   run RackForge.
4. Open `http://localhost:8787` and activate an instrument to start audio.

This edition uses the same headless Core and adaptive Web interface as
Raspberry Pi, built natively for 64-bit Intel and AMD computers. See the
[Linux x86-64 guide](platforms/linux-x86_64/README.md).

### Linux desktop (Flatpak)

1. Download
   [`RackForge-Linux-x86_64.flatpak`](https://github.com/kalexis1994/rackforge/releases/latest/download/RackForge-Linux-x86_64.flatpak).
2. Add Flathub once, for the GNOME runtime it runs on:
   `flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo`
3. Install it for your user: `flatpak install --user RackForge-Linux-x86_64.flatpak`.

It is the same desktop application as on Windows, sharing the sound card
through the desktop's sound server. See the
[Flatpak guide](platforms/linux-flatpak/README.md).

### Windows VST3 preview

Download
[`RackForge-VST3-Windows-x86_64.zip`](https://github.com/kalexis1994/rackforge/releases/latest/download/RackForge-VST3-Windows-x86_64.zip)
and extract it. Copy the complete `RackForge.vst3` directory to a location
scanned by your DAW.

The VST edition receives MIDI, timing, and audio from the DAW and stores its
state in the DAW project. It never opens a second audio device. A physical
`.rfcontroller` can be used, but only one focused RackForge instance can own a
unique controller at a time. See the
[VST3 host architecture](docs/architecture/vst3-host.md).

## Hardware controllers and LITTLE

RackForge can do more than receive notes. Portable `.rfcontroller` packages
translate a controller's keys, faders, encoders, pads, lights, and display into
RackForge actions without placing controller-specific rules inside an
instrument.

The Arturia KeyLab Essential mk3 is the first reference controller. Its package
provides:

- the LITTLE display and navigation;
- `SETTINGS > MIDI`, to choose which keyboards are listened to and to correct
  each one's velocity from the hardware itself;
- `SETTINGS > WEB INTERFACE > ACCESS PIN`, so a machine with no PIN can be
  claimed at the instrument rather than only from a browser;
- dimmed button and pad lighting;
- standard instrument parameter controls;
- master volume and pan;
- long-press return to the active instrument;
- a hardware escape chord that stops sound and returns to the main menu.

The same controller package is used on Windows, Linux x86-64, Android, and
Raspberry Pi.

The browser demo can receive notes from Web MIDI inputs and shows the
declarative controller catalog. The KeyLab Essential mk3 browser driver also
supports the LITTLE display with SysEx permission.

To map an enabled MIDI input to a plugin parameter, open the parameter's
context menu in PLAY and choose **Link MIDI**.
[MIDI Parameter Links](docs/MIDI_PARAMETER_LINKS.md)

## Save it, move it, play it

RackForge restores the active mode, instrument, program, master controls, and
performance library between sessions. Portable `.rfpreset` files let you
export an instrument state with plugin identity and version information, then
import it on another compatible RackForge host.

RackForge is being built toward a simple outcome: prepare a performance on a
desktop, move it to a phone or Raspberry Pi, reconnect the controller and audio
interface, and keep playing the same show.

## Public preview status

Already available:

- cross-platform PLAY and LIVE state;
- portable plugin installation, activation, configuration, and removal;
- Racks, Songs, Song Parts, Setlists, and visual routing graphs;
- embedded PLAY and CONFIG interfaces;
- portable presets and plugin-private resource storage;
- MIDI hotplug recovery and session restoration;
- a velocity reading per keyboard, drawn as a curve, auditioned while it is
  drawn and applied where MIDI arrives;
- an engine that starts with no audio device and no MIDI attached, and adopts
  an interface when one appears;
- Touch Controller keyboard and pads;
- controller displays, LEDs, encoders, and standard parameter mappings;
- protection against concurrent native audio engines.

Current limitations:

- Windows packages are not code-signed.
- Android packages are ARM64 and debug-signed.
- The Linux x86-64 archive uses a headless/Web interface; the Flatpak is the
  native desktop window.
- Raspberry Pi requires a 64-bit Raspberry Pi OS userspace.
- The optional Desktop HTTP server is disabled by default.
- Browser latency and MIDI support depend on the browser and device.

## Guides and help

- [Plugin ABI](docs/PLUGIN_ABI.md) — the `wasm-v1` contract, for any language
- [Windows Desktop guide](apps/rackforge-desktop/README.md)
- [Android guide](apps/rackforge-android/README.md)
- [Raspberry Pi guide](platforms/raspberry-pi/README.md)
- [Linux x86-64 guide](platforms/linux-x86_64/README.md)
- [Linux Desktop guide](platforms/linux-flatpak/README.md)
- [Portable preset format](docs/RFPRESET.md)
- [LIVE performance model](docs/architecture/live-performance.md)
- [Experience system and performance budgets](docs/architecture/experience-system.md)
- [Reliability qualification](docs/RELIABILITY.md)
- [Runtime and process layout](docs/RUNTIME.md)
- [Technical roadmap](ROADMAP.md)

## Build instruments for RackForge

RackForge plugins use portable host contracts instead of platform-specific
audio or filesystem APIs. Start with:

- [Plugin development](docs/PLUGIN_DEVELOPMENT.md)
- [Portable plugin runtime](docs/architecture/portable-plugin-runtime.md)
- [Plugin Web API](docs/WEB_PLUGIN_API.md)

Instrument repositories own their release pipelines and assets such as sample
libraries or firmware. RackForge validates their packages against the public
host contracts before activation.

[Host development and build commands](docs/RUNTIME.md#building-from-source)

## Licence

RackForge itself — the host, its interfaces and the instruments in this
repository — is [GPL-2.0-or-later](LICENSE).

**`rackforge-plugin-sdk` is not.** It is dual
[MIT](crates/rackforge-plugin-sdk/LICENSE-MIT) or
[Apache-2.0](crates/rackforge-plugin-sdk/LICENSE-APACHE), at your choice,
because a guest SDK that a third party links into their own instrument must
not decide that instrument's licence. Plugins you build for RackForge are
yours, under whatever terms you choose.

The same is true by construction of the ABI in
[docs/PLUGIN_ABI.md](docs/PLUGIN_ABI.md): a plugin that implements it directly,
as [`plugins/gain-c/gain.c`](plugins/gain-c/gain.c) does, links nothing of ours
at all.
