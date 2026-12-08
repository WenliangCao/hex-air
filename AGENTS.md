# Hex Air

This repository is **Hex Air**: [Hex](https://github.com/anomalyco/hex) plus cloud
transcription, for its owner's own Mac. It is an independent repository with Hex's
full history, not a GitHub fork. Hex's own guide follows below and still describes
the code; where the two differ, this section wins.

- **Keep it Hex.** Add only what cloud transcription needs. Leave upstream's
  architecture, features, UI, and goldens as they are, and keep Hex Air's code in its own
  files, so upstream merges stay easy. Keep `LICENSE` (MIT) and every copyright notice.
- **Code style.** Simple, low-complexity, production-friendly code: explicit behavior,
  small APIs, clear names, no heavy abstractions or large dependencies for small features.
- **Cargo.** For every Rust build, check, test, run, benchmark or lint, use plain `cargo`:
  on every machine it is huacnlee/cargo, a drop-in Cargo fork that shares one self-pruning
  build directory across all worktrees and projects. Never use `mbx`; never set
  `--target-dir`, `CARGO_TARGET_DIR` or `build.target-dir` (they are ignored); never delete
  `target` or run `cargo clean` to save space. If `cargo -V` does not mention
  `huacnlee/cargo`, stop and report it instead of working around it.
- **Linux for checks, the Mac only for the app.** Run clippy and tests on a Linux server.
  Build the app on the Mac (needs Xcode and `cmake`): `scripts/hex-air/build-app.sh`, then
  `scripts/hex-air/install.sh`, which signs and installs it. The `Hex Air` workflow is a
  fallback, started by hand: macOS runners are slow to get and costly.
- **`gh` picks upstream by default** because of the `upstream` remote. In a new clone, first run
  `gh repo set-default WenliangCao/hex-air`, or `gh workflow` and `gh run` act on Hex itself.
- **Branches.** Work on `main`; upstream's `dev`/`production`, PR, and release rules don't
  apply here. Never push to `upstream`.

## Where Hex Air's code is

- `src/transcription/remote.rs`, `remote/key.rs`, `remote/tests.rs`: both protocols, the
  Keychain, and tests against a local server. It plugs in as `ModelRuntime::Remote` and
  `TranscriptionModelId::Remote` (saved as `remote`).
- `src/app_settings/model_profiles.rs`: the saved cloud profiles. The one in use is always
  `remote_transcription`, so the engine and the CLI know only one server; the rest wait in
  `cloud_profile_catalog`. `src/macos_rune/status_item/model_menu.rs` lists them in the menu bar.
- `src/rune_ui/remote_model.rs`: General's Cloud transcription row and its sheet. The first
  run asks cloud or local before it downloads anything (`Live::asks_source`).
- `src/desktop/i18n/brand.rs`: the app's name. Upstream's copy keeps saying Hex; `tr` renames it
  to Hex Air at run time. Wrap visible text that skips `tr` in `brand(…)`; never edit the tables.
  The `hex` command, its output, and the Hex Microphone device keep their names.
- `src/transcription/lazy_metal.rs`: macOS starts ggml's Metal only for a local model, which saves
  cloud transcription about 40 MB. Call `start()` before any new code that loads a model on the GPU
  or lists GPUs, and hold `cpu_only()` while loading one on the CPU.
- `src/app_paths.rs` `is_hex_air()`: the name, bundle ID, and data folder (`hex-air`), and
  no updates from upstream.
- `scripts/hex-air/` and `.github/workflows/hex-air.yml`: the app and its installer.

Rules: no code per model (a provider's language field in `gateway_language` is the one
exception); the API key never goes in `settings.json`, logs, or errors, and belongs to one
server; Hex Air's strings use `i18n::en_zh`, not upstream's tables.

## Releasing

Hex Air has its own version, the newest heading in `CHANGELOG.md`; `Cargo.toml` keeps Hex's.
A release is always built on an official Hex release: merge its tag
(`git merge vX.Y.Z`), not `upstream/dev`, and name it in the notes' first line,
`**Based on [Hex X.Y.Z](…).**`. `release.sh` refuses anything else.

Write the notes like [Delta's](https://delta.dev/docs/whats-in-the-latest): a flat list under
`✨ New this release`, `⚡ Better than before`, `🔧 Fixes and reliability`, and `🗑️ Removed`,
leaving out empty ones. One change per bullet, one or two sentences, about what the person can
now do ("Choose…", "X no longer…"), with exact menu names and no commit or code talk. List only
what Hex Air changed, not what Hex did.

Add the section, commit, check on Linux, then:

```sh
scripts/hex-air/build-app.sh && scripts/hex-air/release.sh --check
git push origin main && scripts/hex-air/release.sh
```

Push only `main`, never `--tags`: the clone holds Hex's tags too.

## Following upstream

```sh
git fetch upstream dev && git merge upstream/dev
```

Then check on Linux, build, and install. GitHub may enable workflows the merge adds:
`gh workflow list` must show only `Hex Air`, so disable any other with
`gh workflow disable`. Leave the files alone, which keeps merges clean.

---

<!-- tallow -->
# Hex Agent Guide

## Workflow

- `dev` is canonical and ships the Rune desktop UI on macOS, Windows, and Linux (there is no `main`).
- `dev` and `production` accept changes only through pull requests. `.github/`, `CODEOWNERS`, `src/updater*`, `app/update-requirement.txt`, `*.entitlements`, and release/signing scripts require Dax (`@thdxr`).
- Branch from `dev`, open a PR to `dev`, and merge once it compiles locally without waiting on CI (`compile.yml` runs `cargo clippy --locked --bin hex -- -D warnings`; full suites run in Release's `check`/`stable` channels and manual `check-<os>.yml` dispatches).
- Publish app releases from `dev` (`release.yml`). Fast-forward `production` from `dev` only to deploy the production site (`deploy.yml`); never commit directly to `production`.
- Any change to what the window draws must update goldens in the same PR (see [`docs/design-system.md`](docs/design-system.md) §Verification).
- Bump Hex's Rune pin (`rune`, `rune-kit`, `rune-theme-opencode`, `rune-motion` in `Cargo.toml` and `Cargo.lock`) only in a dedicated PR or when a task needs a Rune fix: adapt to Rune's `CHANGELOG.md`, update `cargoGitDependencies."rune-0.0.1"` in `nix/package.nix`, keep `windows` at `0.62.2` for `gpu-allocator` in `Cargo.lock`, and run `scripts/check rune_ui`. Report Rune bugs upstream rather than working around them. Never run `cargo publish`.

## Product & Surface Rules

Hex is a local, observable native-Rust voice appliance (`anomaly.hex`) for macOS, Linux (X11 and compatible Wayland), and Windows (x64 and ARM64). User settings persist in `<Application Support>/hex/settings.json`; deterministic personal transcript transformations live in `~/.config/hex/hex.config.ts` (QuickJS; contract at `site/public/docs/transforms.md`). Full documentation index: [`docs/README.md`](docs/README.md).

- **Labs gate (`src/labs/feature.rs`):**
  Every build shows General, Output, History, **Meetings** (off by default via `meetings.enabled`), **Annotate** (on by default via `capture.enabled`), and Labs. **New, unproven, user-requested, and externally contributed features land in Labs, off by default** — never add a master switch or ship them on by default. Each `labs::Feature` declares its settings key, group, OSes, and audience (`Everyone` or `Dev`; stable builds never list, accept, or run `Dev` labs). Gate where the feature's work starts (worker, thread, capture), not only its UI. Adding, graduating (`GRADUATED` in `src/labs/cli.rs`), or retiring a lab keeps saved settings loading, regenerates `site/src/labs.json`, and runs the Lab checks below plus `bun test` in `site/`.
- **Desktop UI ([`docs/design-system.md`](docs/design-system.md)):** Read before touching any pane, capsule, or picker. Compose `rune-kit` components and Hex pieces (`src/rune_ui/{controls,lists}.rs`) using `rune-theme-opencode` tokens — never color literals or off-scale spacing. Keep shared UI in pane modules and OS behavior in `src/rune_ui/{macos,windows,linux}_host.rs`. `platform::Capabilities` gates per-OS panes/rows and every OS difference must name a reason in `platform::DIFFERENCES` (`parity_tests`). Use sentence case, "Hex" in copy, `desktop::i18n` (`tr`/`tr_fill`/`tr_named` across every language), AccessKit names on every control (`accessibility_tests`), and at most one accent Primary button per screen.

## Repo Map

- **Audio & dictation:** `src/{audio,dictation,suppression,recognition,paste,feedback}/`, `src/keyboard*.rs`, `src/continuation.rs`.
- **Transcription & streams:** `src/{transcription,parakeet}/`, `src/apple_speech.*` ([`docs/streams.md`](docs/streams.md)).
- **Meetings:** `src/meeting/`, `src/calendar*`, `src/microphone_activity/`, `src/apple_intelligence.*`.
- **Annotate:** `src/capture_host/`, `crates/{capture,capture-core,router}/` (`cfg(hex_capture)`; [`docs/hex-annotation.md`](docs/hex-annotation.md)).
- **Desktop hosts & HUD:** `src/{rune_ui,rune_hud,macos_rune,windows,linux,desktop}/`, `src/rune_hud.wgsl` ([`docs/linux.md`](docs/linux.md), [`docs/windows.md`](docs/windows.md), [`docs/nix.md`](docs/nix.md)).
- **Settings, CLI & network:** `src/{app_settings,control,local_api,personal_commands,net,updater}/`, `src/{app_paths,policy}.rs` ([`docs/cli.md`](docs/cli.md), [`docs/transcript-cli.md`](docs/transcript-cli.md), [`docs/downloads.md`](docs/downloads.md), [`docs/plans/release-service.md`](docs/plans/release-service.md)).
- **Ecosystem:** `sdk/typescript/` (`@kitlangton/hex`), `site/` (Worker for `anoma.ly/hex`), `perf/` ([`docs/perf.md`](docs/perf.md)), `ios/` and `android/` ([`docs/specs/hex-words.md`](docs/specs/hex-words.md)).

## Cross-Cutting Invariants

- **Code shape (`scripts/code-shape.py`):** Keep source files under 800 non-test lines (1,500 hard cap; inline `#[cfg(test)]` excluded; test files warn over 1,000). Ceilings in `scripts/file-size-exceptions.txt` only ratchet down (`python3 scripts/code-shape.py --update-exceptions`).
- **Startup & platform guards:** GUI startup must call `keyboard::initialize_layout` on the OS main thread before settings, keyboard-using workers, or Rune start (`rune::prewarm_gpu()` runs on macOS app launches only, never CLI commands). macOS `main` sets `GGML_METAL_TENSOR_DISABLE` first and exits through `desktop/process_exit` (drains workers under a 5 s deadline, then calls `_exit`). Linux `main` sets `DISABLE_RTKIT` before any ALSA/PipeWire stream opens.
- **Real-time capture & single model owner:** Audio capture is lossless against UI, context, inference, and paste stalls; queues stay bounded and accepted dictation jobs finish in submission order. One `TranscriptionEngine` thread owns the loaded dictation model; meeting chunks, Annotate word chunks, and `/streams` yield to dictation and never load a second copy. Widen `GGML_VULKAN_SHADER_TYPES` in `.cargo/config.toml` before adding a catalog model whose weights use tensor types beyond `f32,f16,q8_0,q5_0`. Cohere chunks stay capped at 35 s.
- **Settings resilience & CLI parity (`src/app_settings/persistence.rs`):** Settings errors never prevent launch. Invalid fields default in memory and back up the original to `settings.json.unreadable-<sha256>` (owner-only) before any save; non-object or invalid-JSON files refuse every save until restart. Keep saved JSON backward-compatible (omit unchosen `meetings.retention`; never omit optional fields like `paste_last_hotkey` whose absence restores a nonempty default; preserve missing custom-model selections while falling back at runtime). Every persisted setting requires a `hex settings` key (`every_persisted_setting_has_a_cli_key`), and breaking `/control` or transcript CLI JSON changes must bump `CONTROL_VERSION` / schema versions. Read-only CLIs (`hex history`, `hex meetings list|show|chapters|search`, `hex mcp`) and `/control` callers dispatch before logging, instance locks, GUI, or permissions, and never launch Hex (only `hex start` and `hex restart` launch it).
- **Paths, network, OpenCode, and subprocesses:** Derive user/data/document directories through `app_paths` (and `scrawl_router::user_dirs` in Annotate crates), never `dirs` directly. Make all outbound HTTPS requests through `src/net`, never by shelling out to `curl`. Construct child processes through `desktop::background_process`. Never start, probe, or search for an OpenCode binary; connect only to an already running service registered in `opencode/service*.json` via `desktop/opencode_service` ([`docs/opencode-compatibility.md`](docs/opencode-compatibility.md)). User `hex.config.ts` scripts reach `fetch` or `node:child_process` only after exact content-hash approval (`personal_commands/trust`).
- **Privacy & data liability:** Never persist captured audio by default (`HEX_RETAIN_DICTATION_AUDIO` and Labs › Keep recordings are explicit owner-only opt-ins). Event logs (`live.ndjson`, `process.log`, owner-only and trimmed under 10 MB) never record dictated text, full URLs, window titles, or transform payloads — `History` (7-day default retention, 10k entries / 16 MiB caps) is the only dictation text store. Meeting expiry and `hex meetings delete` move folders to the Trash (never `rm`; expiry never touches exported Markdown). Hugging Face cache scans (`found_models`) happen on demand, header-only and read-only. Keep private hostnames, devices, paths, accounts, and internal model names out of commits, PRs, fixtures, and screenshots.
- **Wayland & Linux boundaries ([`docs/linux.md`](docs/linux.md)):** Keep one general Wayland path (portals + `wl-copy` + `wtype`/RemoteDesktop; no compositor-specific code, raw input devices, or `uinput`, and XWayland only for the input-free HUD or explicit `gnome-*` Labs while XWayland already runs). Bind all GlobalShortcuts in one session with one `BindShortcuts` call and never bind Escape on the portal.
- **Release & updater security boundary ([`docs/releasing.md`](docs/releasing.md), [`docs/windows-signing.md`](docs/windows-signing.md)):** Build jobs run with zero secrets; sign/publish/deploy jobs sparse-checkout only `.github/release/`, pin actions by SHA, and verify `SHA256SUMS`. Never overwrite published artifacts, never escalate privileges in updaters, and **never delete `docs/releases/*.md`** (changelog + stable release gate, alongside `scripts/check-onboarding.sh`).

## Development & Verification

```sh
./scripts/setup.sh && ./scripts/setup-parakeet.sh
scripts/check                          # fmt, clippy, code-shape, and cargo-nextest (read full output)
scripts/check meeting::query           # fmt, then matching nextest cases only
scripts/check labs control::settings every_lab_card_string_has_every_language
HEX_UPDATE_LABS_JSON=1 scripts/check labs::web  # regenerate site/src/labs.json after lab changes
cargo run -- status --json             # query running Hex over /control (docs/cli.md)
cargo run -- app -- --snap /tmp/hex-settings.png --scene mac-settings --theme dark
./scripts/test-app-identity.sh         # macOS bundle identity check
./scripts/test-install-linux-release.sh  # Linux installer + signature check (x86_64/aarch64)
```

- **Tests & headless UI:** Always run `scripts/check [filter]` rather than raw `cargo test` (`.config/nextest.toml` bounds hung tests). `--snap` renders fixture `SCENES` in `src/rune_ui/scenes.rs` without starting the runtime or touching user data (on GPU-less Linux, set `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`). Never play live audio or wake displays during automated tests; `HEX_AUDIO_FIXTURE=<wav>` feeds real-time fixture audio without opening a microphone. Use `termctrl` to check `hex dev dashboard` TUI changes.
- **Benchmarks ([`docs/perf.md`](docs/perf.md)):** `strobe.json` and `perf/*.bench.ts` drive isolated release builds through AccessKit element keys; keep benchmarked keys stable and add a case alongside performance changes.
- **TypeScript SDK (`sdk/typescript`, `@kitlangton/hex`):** User-facing SDK changes require a Changeset under `sdk/.changeset/`. From `sdk/`, run `bun install --frozen-lockfile`, then in `sdk/typescript/` run `bun run check && bun run test && bun run build && npm pack --dry-run`. Releases publish via `.github/workflows/release-typescript.yml` (`--latest=false`), never direct `npm publish`.
