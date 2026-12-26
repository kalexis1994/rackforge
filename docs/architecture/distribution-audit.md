# Stage 4 · Distribution rehearsal

## What this verifies

The first [R8](v1-readiness.md) check reads actual package bytes from Windows
Standard, an Android APK, a Linux or Pi tarball, or the staging directory.
The staging result alone cannot prove what shipped. No host or plugin binary
from the candidate runs. The offline Rust helper uses the current host's
API, parameter, preset, symbol and SMALL parsers. Historical reports therefore
describe compatibility with this checkout.

The audit requires a one-to-one match against the chosen pin table by SHA-256,
then checks package and runtime identities, required files, packaged resources
and SMALL parameter references. For Windows CI the audit also looks for the
exact driver bytes inside Desktop and the exact controller manifest in that
driver. The report lists available native files. Runtime selection still
depends on platform, installed trust records and loading success.

The Windows Standard workflow includes `distribution.json` with its artifacts
on main and manual builds. Controller actions and layer targets are compared
by ID for mapped plugins present in the distribution. Windows CI uses
`--strict-bindings` to fail on missing actions or layer targets after writing
the report. Strict mode also resolves each assigned slot through the SMALL
menu at schema defaults, including momentary controls and alternate banks.
This checks whether a control can produce an edit. It does not cover every
conditional assignment or confirm physical input. Omit that flag when
investigating historical packages. Pins with
`requires_instrument_home` require paged instrument sections and all three
optical symbols. Other plugins can continue to use a generic interface.

## Repeat locally

Use Python 3.11 or newer, the pinned Rust toolchain and a populated Cargo
cache. Run from the repository root. Use the exact pins from the matching
source revision. For example, with PowerShell 7 and the published Windows
executable already downloaded to an isolated working directory:

```powershell
git show v0.1.44:tools/fetch-official-plugins.py > target/pins-0.1.44.py
python tools/audit/distribution.py --exe target/RackForge-Windows-x86_64.exe --pins target/pins-0.1.44.py --output target/published.json
python tools/audit/distribution.py --packages dist/bundled-plugins --controller-manifest hardware/controllers/arturia-keylab-essential-mk3/package/rackforge-controller.toml --output target/staged.json --strict-bindings
python tools/audit/distribution.py --archive dist/android/standard/RackForge-debug.apk --output target/android.json
python -m unittest tools.tests.test_distribution
cargo test --locked -p rackforge-surface-runtime --example check_distribution_metadata
```

Use a fresh staging directory containing only the pinned packages, including
the default piano. To check a Windows build with its driver, pass
`-AuditDistribution` to `tools/build-windows-desktop.ps1` for Standard.
The executable scanner handles the ordinary single-volume ZIPs embedded by
this build. It does not support ZIP64 package containers. Verify the provenance
of the host separately. A successful inventory alone does not establish that
the application can start, play audio or migrate user data.

## Initial results

| Candidate | Package evidence | SMALL evidence |
| --- | --- | --- |
| Published Windows v0.1.44 | 14 embedded packages matched the tag. Host SHA-256 matched the release SHA256SUMS.txt. | No packaged SMALL definitions or optical tiers. RF-Organ 0.53.2 declared 21 programs. |
| Windows Standard local debug build, no sibling artwork | 14 embedded packages matched staging. The exact controller driver and manifest matched. | Same metadata and binding gaps as staging. |
| d044e9c1 staging | 14 exact pins | Nine dashboard Homes, 27 optical drawings and 137 action declarations. None of the nine declared a paged instrument Home. |
| [d044e9c1 Android, Linux and Pi artifacts](https://github.com/kalexis1994/rackforge/actions/runs/51918910140) | All three matched the same 14 staged digests. | Same packaged metadata. |

Controller 0.27.0 expects five action IDs absent from RF-Organ 0.53.4 in
its primary assignments and six more in Bank 2. The primary gaps are
`rotary-power`, `rotary-speed`, `rotary-fast-hold`, `drawbar-sync` and
`scanner-cycle`. The second bank lacks V1 through V3 and C1 through C3.
The other eight mapped instruments resolved their static action IDs.
These are package findings. An installed development plugin may differ.

## Synchronized instrument releases

The next Standard pin set keeps the five other packages unchanged. A fresh
download of all 14 packages included nine paged instrument Homes with 66
sections, 27 optical symbols and 146 declared actions. At schema defaults
the SMALL menu generated edits for all 150 controller assignments across
primary, alternate and second banks. Assignments can reuse an action.

RF-Organ 0.53.5 supplies the eleven missing IDs above. Both controller banks
resolve against the released package. The audit checks all nine drawbar
capture references even when the current choice does not trigger capture.
A separate isolated Windows smoke test enumerated 29 programs and 105
parameters, loaded Straight 888, rendered audio and exercised output level.

## Remaining gates

Rehearse clean installation and migration in disposable data roots. Compare
the selected runtime, resolved maps, rendered Homes and playable programs
against the report. Check preservation of user maps, offline recovery,
interrupted activation and rollback. Qualify physical devices and each host
profile separately. The static audit cannot certify these gates.
