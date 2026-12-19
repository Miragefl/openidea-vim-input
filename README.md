# openidea-vim-input

An [OpenIDEA](https://github.com/l0ng-ai/openidea) plugin: leave Vim insert mode and the macOS input source switches to English on its own; come back to insert and the input source you were using is restored. The macOS counterpart of JetBrains IDEAVim's `keep-english-in-normal-and-restore-in-insert`.

[中文说明](README.zh-CN.md)

## What it does

- Leaving `insert` / `replace` (to `normal` / `visual`) remembers the current input source and switches to English, so `dd`, `/` and friends are not eaten by a Chinese IME.
- Entering `insert` / `replace` restores the remembered source — no manual switching back.
- *Context-aware restore* (optional): skip restoring when the character before the caret is ASCII, e.g. you just typed English inside a comment.
- A status bar item shows the phase: `EN` / `中` / `未启用` (helper unavailable) / `关` (disabled); click it to toggle.
- If the helper cannot run (permission revoked, binary replaced) you get one warning with a button that opens the permissions page — no error spam.

## Requirements

- macOS — the helper uses the Carbon `TIS` input-source API.
- OpenIDEA ≥ 0.1.61 (plugin API 1.24) with the built-in Vim mode enabled.
- Rust stable with the `wasm32-wasip2` target and the `openidea-plugin` CLI:
  `cargo install --locked --git https://github.com/l0ng-ai/openidea --tag v0.1.61 ide-host --bin openidea-plugin`
- Xcode Command Line Tools (`swiftc`) to build the helper.

## Install

### From a GitHub release

1. Download `viscum.vim-input-<version>.oiplugin` and `openidea-vim-input-helper-<version>-darwin-arm64.zip` from [Releases](https://github.com/Miragefl/openidea-vim-input/releases); unzip the helper (`unzip` keeps the executable bit).
2. OpenIDEA → **Settings › Plugins → Install Plugin from Package File…** → pick the `.oiplugin` → accept. The package is unsigned, so the install page says so.
3. Grant `process:openidea-vim-input` and choose the unzipped `openidea-vim-input` as its executable → **Reload**. No `.ideavimrc` changes are needed.

### From source

```sh
git clone https://github.com/Miragefl/openidea-vim-input
cd openidea-vim-input
scripts/build-helper.sh   # → dist/openidea-vim-input, the input-source helper
cargo test                # optional: 73 tests against the SDK's mock host
openidea-plugin build     # → dist/plugin.wasm
openidea-plugin link      # load this folder in the IDE
```

Then in OpenIDEA: **Settings › Plugins** → enable *Vim Input* → grant `process:openidea-vim-input` and pick `dist/openidea-vim-input` inside the cloned folder as its executable → **Reload**.

## Commands (Find Action)

| Command | Does |
|---|---|
| Vim Input: Toggle | enable / disable (the status bar item does the same) |
| Vim Input: Switch to English Now | same as leaving insert mode |
| Vim Input: Restore Input Source Now | same as entering insert mode |
| Vim Input: Open Permissions | open the plugin's permissions page |

## Settings (Settings › Plugins › Vim Input)

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | master switch |
| `restoreInInsert` | `true` | restore the remembered source when entering insert / replace |
| `contextAware` | `false` | skip restoring when the character before the caret is ASCII (needs `editor.read`) |
| `englishSource` | `""` | input source id to switch to; empty = auto (prefers `com.apple.keylayout.ABC`) |
| `statusBar` | `true` | show the status bar item |

## Known limitations

- macOS only.
- Switching the input method by hand *while in insert mode* is not tracked.
- Remote project windows: nothing is switched (the plugin runs remotely; at most one notification).
- The plugin instance is recycled after about five minutes idle; the next mode switch rebuilds its state from `storage`, behaviour is unchanged.
- Verified with WeChat Input (`wetype.pinyin`); Sogou and Baidu IME are untested.
- The helper binary ships as a separate release asset — the package format only carries files the manifest references — and is Apple Silicon only for now.

## Development

```
plugin.toml             manifest: commands, capabilities, settings schema
src/lib.rs              Plugin: input-mode-changed events → helper calls → status bar / notification
src/state.rs            settings, storage keys, phase logic (pure, unit-tested)
src/helper.rs           HelperRunner trait: host::run_command wrapper + fakes for tests
helper/main.swift       macOS helper: read | english [--target id] | select <id> | version
scripts/                build-helper.sh, test-helper.sh
tests/                  integration tests against the SDK's MockHost
```

```sh
cargo test && cargo clippy --all-targets
openidea-plugin build && openidea-plugin check
scripts/test-helper.sh
```

## Credits

- JetBrains IDEAVim's `ideavim_extension` option `keep-english-in-normal-and-restore-in-insert` is the reference behaviour.
- [OpenIDEA](https://github.com/l0ng-ai/openidea) plugin SDK.

## License

MIT © Miragefl
