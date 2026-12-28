# RF-ASIO playback timing comparison

## WDM Kernel Streaming

The following runs used 48 kHz, 64 ASIO frames and five seconds of silence
per backend. The same endpoint ID was pinned for all three runs in each row.
The first three timing columns are software output estimates. The last
three are the measured 99th percentile gaps between callbacks. All values
are in milliseconds. No overloads or sample position errors were reported
in this run.

| Output | PortAudio | WASAPI | KS | PA p99 | WASAPI p99 | KS p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Logitech PRO X 2 | 3.000 | 3.000 | 1.333 | 3.672 | 3.682 | 2.970 |
| NVIDIA HDMI | 3.000 | 3.000 | 2.292 | 3.018 | 3.031 | 1.349 |
| Realtek Digital | 3.000 | 3.000 | 2.000 | 3.009 | 3.011 | 1.349 |

WaveRT returned two 64-frame regions. The estimate includes one region
plus the reported hardware FIFO (46 frames on NVIDIA, 32 on Realtek).
WaveCyclic queues two packets and estimates one outstanding packet. It
does not include the unknown USB or wireless device delay. These estimates
use different accounting and cannot establish a physical latency ranking.
Verify with a physical loopback and RackForge processing a real project.

Earlier 3.5-second runs exposed important limits.

- NVIDIA reported two overloads at 32 frames and one at 64. The KS adapter
  reports a repeated writable half or work exceeding its processing period.
  Neither condition alone measures lost samples. At 128 frames the estimate
  rose to 3.625 ms and there were no warnings.
- Realtek at 32 frames and 48 kHz reported 1.333 ms, with a 0.691 ms p99
  callback gap. At 128 frames it reported 3.333 ms.
- Logitech originally reported 3,507 deadline overruns with 32-frame writes.
  The revised packet writer supplies two 32-frame ASIO blocks per 64-frame
  packet at 48 kHz. A repeat reported zero overloads and a p99 of 2.964 ms.
  Standalone KS opens also intermittently failed with 0x800705AA. The
  paired comparison ran KS immediately after WASAPI exclusive released the
  endpoint. A successful comparison does not guarantee standalone availability.

Two additional 12-second Realtek KS runs at 96 kHz tested the lower limit.
At 32 frames the estimate was 1.000 ms with one overload and a 0.356 ms p99
gap. At 64 frames the estimate was 1.333 ms with no overloads and a 0.685 ms
p99 gap. The FIFO contributed 64 frames in both runs. Start at 64 frames
and 48 kHz when testing a real session, then compare DSP load at 96 kHz.

Reproduce with `./platforms/windows/rf-asio/compare.ps1 -IncludeKS -Frames 64 -Duration 5000 -Endpoint $id`
after setting $id to an output from rf-probe --list.

## Original WASAPI baseline

The smallest observed exclusive WASAPI period was **3.000 ms** on all three
outputs. Both builds reported 144 frames at 48 kHz for each ASIO size.
The native driver requested blocks as short as 32 frames (0.667 ms), but
Windows returned 144. At 96 kHz Realtek returned 288 frames. Each endpoint
advertised a 3 ms minimum through GetDevicePeriod.

## Paired measurements

Each cell containing two times shows **PortAudio / native WASAPI** in ms.
The [comparison script](compare.ps1) ran the reference first, then the
native build on the same pinned endpoint. Each test played silence for three
seconds in its own process. The 99th percentile and maximum describe gaps
between ASIO callbacks, including callbacks issued in batches. Values are
rounded to microseconds. The native implementation estimates output latency
from endpoint capacity and the reference uses PaStreamInfo.outputLatency.

| Output | Mode | Hz | ASIO frames | Reported ms | p99 gap ms | Max gap ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| PRO X 2 | Exclusive | 48000 | 32 | 3.000 / 3.000 | 3.037 / 3.022 | 6.841 / 6.777 |
| PRO X 2 | Exclusive | 48000 | 64 | 3.000 / 3.000 | 3.683 / 3.693 | 6.853 / 6.787 |
| PRO X 2 | Exclusive | 48000 | 128 | 3.000 / 3.000 | 3.697 / 3.708 | 6.607 / 6.754 |
| PRO X 2 | Shared | 48000 | 64 | 22.000 / 22.000 | 10.946 / 10.639 | 13.704 / 13.318 |
| NVIDIA HDMI | Exclusive | 48000 | 32 | 3.000 / 3.000 | 3.017 / 3.018 | 3.162 / 3.176 |
| NVIDIA HDMI | Exclusive | 48000 | 64 | 3.000 / 3.000 | 3.035 / 3.057 | 3.182 / 3.168 |
| NVIDIA HDMI | Exclusive | 48000 | 128 | 3.000 / 3.000 | 3.094 / 3.081 | 3.181 / 3.186 |
| NVIDIA HDMI | Shared | 48000 | 64 | 22.000 / 22.000 | 10.771 / 10.024 | 11.447 / 10.175 |
| Realtek | Exclusive | 48000 | 32 | 3.000 / 3.000 | 3.010 / 3.006 | 3.093 / 3.128 |
| Realtek | Exclusive | 48000 | 64 | 3.000 / 3.000 | 3.031 / 3.022 | 3.140 / 3.105 |
| Realtek | Exclusive | 48000 | 128 | 3.000 / 3.000 | 3.038 / 3.049 | 3.097 / 3.149 |
| Realtek | Shared | 48000 | 64 | 22.000 / 22.000 | 10.760 / 10.042 | 11.473 / 10.161 |
| Realtek | Exclusive | 44100 | 64 | 3.265 / 3.265 | 3.284 / 3.284 | 3.396 / 3.346 |
| Realtek | Exclusive | 96000 | 64 | 3.000 / 3.000 | 3.005 / 3.005 | 3.098 / 3.088 |

The native exclusive GetStreamLatency result agreed with buffer duration.
In shared mode Windows returned zero for GetStreamLatency, an engine period
of 480 frames and a capacity of 1056 frames. The 22 ms estimate uses that
capacity. It does not establish the actual delay of a particular sample.

## Interpretation

- No WASAPI configuration showed a lower reported output latency with native WASAPI.
  Differences in callback timing from a single run cannot establish a winner.
- All 28 runs passed sample position, ordering and callback count checks.
  Neither build reported overloads. The native driver flags processing that
  exceeds one engine period and PortAudio forwards reported underflows.
  Neither check rules out dropped audio or scheduling delays.
- The headset had the largest exclusive callback gaps. Neither these gaps
  nor the WASAPI latency estimate measure wireless transport delay.
- Use 48 kHz and 64 frames as a starting point. Validate the same project
  under DSP load and use physical loopback before drawing conclusions
  about end-to-end latency. A smaller ASIO block increases callback count
  even when the endpoint period stays fixed.

## Reproduction

Build both DLLs per [the README](README.md), then repeat for each endpoint
with its RF_ASIO_ENDPOINT set in the calling shell. The last command was
run only on Realtek Digital Output.

~~~powershell
./platforms/windows/rf-asio/compare.ps1 -Duration 3000
./platforms/windows/rf-asio/compare.ps1 -Duration 3000 -Frames 64 -Shared
./platforms/windows/rf-asio/compare.ps1 -Duration 3000 -Frames 64 -Rates 44100,96000
~~~
