<p align="center">
  <img src="assets/branding/app-icon.png" alt="MewSynthVX" width="104" height="104">
</p>

# MewSynthVX

MewSynthVX is a singing voice and instrument editor built with Rust and egui. It runs as a desktop app, a VST3 instrument, or an ARA2 plug-in. [Morpheus799](https://github.com/Morpheus799) maintains this independent fork of [ItsPoofy/RynthVX](https://github.com/ItsPoofy/rynthvx), based on version 1.5.0.

[Downloads](https://github.com/Morpheus799/MewSynthVX/releases) · [Setup](#resources-and-configuration) · [Build](#build-and-run) · [中文指南](README.zh-CN.md) · [Upstream README](https://github.com/ItsPoofy/rynthvx/blob/master/README.md)

## Changes from upstream 1.5.0

- **SV1 AI compatibility** adds G5d duration models (`_pdcnv0` through `_pdcnv2`), the `_f0ds3b` pitch model, two-axis `_ddsf3c` sampling and NHNTV1 vocoders. The harmonic queue adapts to each vocoder's gain factors.
- **Phoneme timing** uses the same sustain allocation and frame rounding for native SV1 and G5d models. Per-phoneme duration scaling follows class allocation. G5d preserves phoneme identities and flags missing symbols that fall back to silence.
- **Project conversion** asks once before converting an SV1 project. Conversion updates pitch and tension and resets AI retakes and phoneme strengths. The first save requires a separate file to preserve the original. Warnings for other older versions can be restored in editor settings.
- **Dictionary export** checks the voices using each dictionary. Legacy-only dictionaries can be exported without a phoneme converter. Missing or mixed voice families retain the original provenance.
- **Bundled phoneme tables** provide a fallback subset of `clf-data` and `clf-data2`. Configured resources take priority.
- **Independent distribution** gives MewSynthVX its own installer, plug-in IDs, preferences, default render cache and GitHub release channel.

## Install and update

Choose a package from [MewSynthVX Releases](https://github.com/Morpheus799/MewSynthVX/releases). Close your DAW before installing or updating plug-ins.

| Platform | Download | How to use it |
| --- | --- | --- |
| Windows x64 portable | `MewSynthVX-windows-x86_64-portable.zip` | Extract the entire ZIP and run `MewSynthVX.exe`. Includes the editor and CLI. No file associations or plug-ins. |
| Windows x64 installer | `MewSynthVX-windows-x86_64.exe` | Select the editor, plug-ins, or both. Installing the editor registers an Open With handler for `.rvp` and preserves existing defaults. Plug-ins go in `%CommonProgramFiles%\VST3`. |
| macOS (Apple silicon) | `MewSynthVX-macos-arm64.pkg` | Select Customize to choose components. Plug-ins go in `~/Library/Audio/Plug-Ins/VST3`. |

Linux x64 and Intel Mac packages remain available in [v1.5.0-mew](https://github.com/Morpheus799/MewSynthVX/releases/tag/v1.5.0-mew). For newer versions, build from source using the [Linux](#linux) or [macOS](#macos) instructions below. Linux plug-ins require an X11-compatible host.

Windows and macOS installers are unsigned. The desktop app checks for updates every 24 hours. You can also use **Help → Check for Updates**. Checks and downloads use proxy environment variables and the Windows or macOS system proxy settings. Pause a download or check again after a network interruption or restart to resume it. Servers without range support restart the download from the beginning.

The editor caches downloads under `updates` in your profile and checks file size and SHA-256 before each use. The installed editor restarts after installation. For portable and plug-in updates, click **Show in folder**, then close the editor or host before extracting the ZIP or running the installer.

MewSynthVX uses distinct plug-in class IDs. Keep RynthVX installed for DAW sessions that reference its plug-ins. To migrate a project, export it from the original plug-in and open it in MewSynthVX.

## Project tabs

The standalone editor opens projects in one window per settings directory. Select multiple files, drop projects together or launch the editor again with file paths. Reopening a file activates its existing tab. VST3 and ARA keep one project per host instance.

- Drag tabs to reorder. Click + or double-click empty space to create a project. Middle-click or press `Ctrl+W` to close. Cycle with `Ctrl+Tab` and `Ctrl+Shift+Tab` (⌘ on macOS).
- Each tab preserves its undo history, selection, view, playhead and recovery snapshot. Switching pauses the previous tab. A dot marks unsaved edits. Quitting prompts for each dirty project.
- Only the foreground project owns audio output and MIDI. One recently accessed background project retains synthesis state until idle. Background requests reactivate synthesis on demand and can reuse compatible loaded voice resources.

After a normal exit, the standalone editor restores the window position, size and maximized state, the order of saved project tabs, the active tab and each editing view. Playback stays paused at the previous position. Files specified at launch take focus. Missing files are skipped. The profile's `desktop-session.json` stores only paths and interface state. Save untitled projects before quitting. Discarded changes stay discarded.

## Connect an external agent

The minimized standalone editor continues to process queries, previews, automatic edits and authorized audio requests. Edits requiring approval return `APPROVAL_REQUIRES_WINDOW`. Restore the window and recheck the project before requesting approval. Reopened projects get fresh IDs.

The CLI and MCP log bridge request times, duration, request ID, action and result code in `agent-bridge/requests.jsonl` under your profile. The log resets at 2 MiB and excludes arguments, scripts, project paths and credentials. During a request, `BRIDGE_TIMEOUT` indicates a response timeout, `SESSION_CHANGED` a new session and `BRIDGE_CLOSED` a closed bridge.

1. Go to **Settings → Experimental → Automation** and turn on **Enable Local Agent Bridge**. The bridge is off by default. Only one window per settings directory can host it.
2. Choose **Read only** for queries, **Ask for approval** (default) to review each edit, or **Automatic** for direct undoable edits by connected local clients. Switching permissions starts a new session and cancels pending approvals.
3. Select **MCP configuration**, click **Copy configuration** and merge the JSON into a client that supports `mcpServers`. Alternatively launch the adjacent CLI with the single argument `mcp`. The local server uses stdio and opens no network ports.
4. Close Settings. Start with `ping` and `list_projects`. If several projects are open, bind your connection with `select_project` or pass `projectId` per call. CLI users can run `project list`, then `--project ID project status`. Switching tabs never redirects an agent. A closed project ID expires even if you reopen the same file. Read `get_project` and `get_editor_context` for the intended project. Recheck the target and revision before writes. Call `preview_script`, then pass `expectedRevision` and either the returned `previewToken` or the original `code` to `run_script`. The **Connection guide** and **Bridge JSON** options remain available for CLI and custom clients.

The arrangement and piano roll rulers and horizontal scrollbars mark affected passages. Blue indicates preview, purple editing, amber pending approval and green recently applied edits. The status bar shows track and bar numbers. Markers leave selection, playhead and scrolling under your control. The approval card is movable. You can keep working and stale writes will be rejected.

The standalone editor includes `MewSynthVX.Cli.exe` on Windows and `Contents/MacOS/mewsynthvx-cli` in the macOS app bundle. The copied guide includes the local CLI path when available. An external agent can create vocal tracks, set tempo and meter, choose installed singers, import monophonic MIDI, edit notes, lyrics, phonemes and automation, and query synthesized pitch and phoneme timing.

```powershell
.\MewSynthVX.Cli.exe ping
.\MewSynthVX.Cli.exe docs script-api
.\MewSynthVX.Cli.exe script run --code 'print(mew.tracks())' --dry-run
```

Dry runs work on a disposable copy even in read-only mode. Pass the preview revision with `--revision` when applying. Approval shows the proposed changes. Reject or press Esc to discard the batch. Each applied script is one undo step. Playback, saving and export remain under your control. See the [script API and limits](docs/agent-script-api.md).

**Audio clips** are off by default. Enable **Settings → Experimental → Automation → Allow agents to access audio clips** to use `render_audio_range` for vocal, dry vocal, virtual instrument or mixed passages by bar or second. It returns a temporary WAV path or native MCP audio with `delivery: "audio"`. There is no duration cap. Prefer file delivery for long passages to avoid client message size limits. This permission allows even read-only clients to retrieve clips without per-request approval. Mixes can include recordings and backing tracks. Enable it only for trusted clients.

**Local edits and auditions**. Read a passage with `get_curve` and replace points with `g.replaceCurveRange`. With audio access enabled, pass a preview token or script to `preview_render_audio_range` to audition a single vocal or dry track on a copy. Auditions leave project state and undo history intact. Query readiness with `get_synthesis_status` or set `waitMs` on a render to wait up to 30 seconds for synthesis. Applying a token consumes it even if approval is denied.

Bridge JSON provides discovery information for local file protocol v3. Keep the contents of `host.json` private. The copied configuration omits session credentials.

## Resources and configuration

Supply your own voice and instrument libraries and any required companion models. Some newer voices require a separate `phoneme-table.tsv` or duration model. The first-run wizard helps you add existing libraries.

On Windows, the wizard detects supported installations and lets you choose which resources to use:

- **Read from their current folders:** keep resources where they are and add those locations to MewSynthVX.
- **Copy into MewSynthVX:** copy resources into the managed library so they remain available if you remove the original installation.

You can skip the wizard and configure resources later in **Settings → Resources**. On Linux and macOS, add your resource folders manually there; installation detection is currently Windows-only.

### Add voices and instruments

- To use existing libraries in place, choose **+ Add Folder** under **Voices** or **Instruments**. Keep those folders available and use **Rescan** after changing their contents externally.
- To install copies, choose **Open Product Manager ↗** and drag bank packages or bank folders into Product Manager.
- For modern voice and instrument banks, drop the complete ID folder. Preserve the `<id>/<revision>/*.dnni` structure and accompanying metadata.

### R2 legacy synthesis

**Use the original legacy edition of an R2 bank for legacy synthesis.** R2 banks repackaged for R3 use the current engine's compatibility mode instead. The bank edition you load determines which engine is used.

### Supporting resources

- **Phoneme data:** under **Settings → Resources → Phoneme Data**, add the data folder or its installation folder. Detected formats appear beside each source. Different voice generations may require different phoneme data.
- **Room effects:** select your `.drirpack` file under **Settings → Resources → Instruments → Room Pack**.

When installing optional components, preserve their `models` subfolders and restart MewSynthVX afterward. **Advanced Overrides** are available for manual troubleshooting; they are not required for normal folder setup.

### Supported resources

| Type | Windows | Linux | macOS |
| --- | --- | --- | --- |
| R1 STD | Supported | Supported | Supported |
| R2 STD | Supported | Supported | Supported |
| R2 AI | Supported | Supported | Supported |
| R2 AI Flat | Supported | Supported | Supported |
| R3 AI | Supported | Supported | Supported |
| R3 AI 2 | Supported | Supported | Supported |
| Inst | Supported | Supported | Supported |

### Configuration and library locations

On first use, MewSynthVX can copy existing preferences and resource paths from RynthVX. Subsequent settings are independent. Both projects can use the same managed voice and instrument libraries.

| Platform | Settings and default render cache | Shared resources |
| --- | --- | --- |
| Windows | `%LOCALAPPDATA%/MewSynthVX` | `%LOCALAPPDATA%/RynthV` |
| Linux | `$XDG_CONFIG_HOME/MewSynthVX` | `$XDG_CONFIG_HOME/RynthV` |
| macOS | `~/Library/Application Support/MewSynthVX` | `~/Library/Application Support/RynthV` |

On Linux, use `$HOME/.config` when `XDG_CONFIG_HOME` is unset or is not an absolute path. The managed library lives in `Library/Voices`, `Library/Instruments`, and `Library/Phonemes` inside the resource directory. Additional folders selected in Settings are read in place.

MewSynthVX manages its fallback tables in `Library/Phonemes/bundled-v1` under the settings directory. Add your custom tables in Settings. See the [third-party notices](THIRD-PARTY-NOTICES.txt) and [MIT license](LICENSE).

## Build and run

Requires Rust 1.99.0, as specified in `rust-toolchain.toml`.

For local development, run `cargo run --locked --profile fast`. This keeps the release optimization level, disables LTO and uses 16 code generation units per crate. Outputs go to `target/fast/`. Pass `-Profile fast` to the Windows packaging scripts or run `bash installers/package.sh fast` on macOS and Linux.

### Versioning

The [root Cargo.toml](Cargo.toml) defines the version number and public release name.

- **Version number** `workspace.package.version` is the three-part Cargo version, for example `1.7.0`. The editor, plug-ins and installers share this version.
- **Version name** `workspace.metadata.mewsynthvx.version-name` starts with the package version, for example `1.7.0-mew`. It appears in About, the CLI, MCP and GitHub Releases.

The updater identifies releases by the complete `v<version-name>` tag and skips lower package versions. Update the root `Cargo.lock` when changing the version number. Release notes can go in `installers/notes/<tag>.md`.

Resource overrides prefer the `MEWSYNTHVX_` environment variable prefix and still accept the old prefix.

### GitHub Actions

Select **Run workflow** under **Build and release MewSynthVX**. Manual builds default to `fast`. Download the artifact prefixed with `fast-` for the packages and `cargo-timing.html`. The first build populates a separate cache for this profile.

- `platform=all` builds Windows x64 and macOS arm64 in parallel. The Mac job prefers Apple silicon and tries Intel cross-compilation if the native job ends without an artifact. Choose `macos_runner=intel` to bypass a long native queue.
- Version tags use the `release` profile with Thin LTO and parallel code generation units (`librnni` keeps one unit), and upload `cargo-timing.html` in a separate `timings-release-*` artifact. For manual publication, build `master` with `profile=release` and `platform=all`, then enter the successful run ID in `source_run` on a second dispatch. Build options are ignored when reusing artifacts.

### Windows

Requires MSVC, the Windows SDK, and a graphics card that supports DirectX 12.

```powershell
cargo run --release
```

The Cargo package name is `mewsynthvx`. To create the portable Windows ZIP in `dist/`, run the following in PowerShell 7 from the repository root.

```powershell
cargo build --release --locked -p mewsynthvx --bin mewsynthvx --bin mewsynthvx-cli
if ($LASTEXITCODE) { throw "Build failed" }
./scripts/package_portable.ps1
```

#### VST3 and ARA2 plugins

Build, package, and install `MewSynthVX Plugin.vst3` and `MewSynthVX ARA.vst3` on Windows:

```powershell
cargo build --release -p mewsynthvx_plugin_vst3 -p mewsynthvx_ara_vst3
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts\package_vst3.ps1 -Profile release
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts\install_vst3.ps1
```

Run `install_vst3.ps1` from an Administrator PowerShell prompt to copy the bundles from `target\vst3\` into `C:\Program Files\Common Files\VST3`.

### Linux

Supports X11 and Wayland, using Vulkan or OpenGL. Example build commands for Ubuntu 24.04:

```sh
sudo apt install build-essential pkg-config libssl-dev libasound2-dev libwayland-dev libxkbcommon-dev \
  fontconfig fonts-noto-cjk libvulkan1 libegl1 libgl1 xdg-desktop-portal xdg-desktop-portal-gtk
cargo build --release --locked --bins
./target/release/mewsynthvx
```

Requires working graphics drivers, an ALSA audio device, and the XDG portal backend for your desktop environment. On KDE, use `xdg-desktop-portal-kde`.

### macOS

Requires Xcode Command Line Tools and a Mac that supports Metal. Before the first build, install the command line tools:

```sh
xcode-select --install
```

Then build and run from the project directory:

```sh
cargo build --release --locked --bins
./target/release/mewsynthvx
```

For command line synthesis and diagnostic tool usage, run:

```sh
cargo run --release --locked --bin mewsynthvx-synth -- --help
```
