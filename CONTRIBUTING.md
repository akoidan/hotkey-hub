# Contributing

## Prerequisites
- [Rust](https://rustup.rs/), stable
- A C compiler for Lua: Visual Studio Build Tools with "Desktop development with C++" on Windows, `gcc` on Linux
- X11 on Linux. macOS isn't supported.

### Arch Linux
```bash
sudo pacman -S rustup gcc xdotool xorg-server-xvfb
rustup default stable
```

## Commands
```bash
cargo run -- --config-file my.lua            # run the app
cargo test --workspace                       # on Linux needs X: xvfb-run cargo test --workspace
cargo test -p hotkey-hub -- --ignored        # presses Ctrl+F23 on this PC and checks that it arrives
cargo clippy --workspace --all-targets       # must have no warnings
cargo fmt
cargo build --release                        # target/release/hotkey-hub
node scripts/config-doc.js                   # CONFIG.md from types/hotkey-hub.d.lua
```

## Crates
| Crate | Job |
|---|---|
| `app` | command line, startup, `/reload` api, connects the other crates. The binary is `hotkey-hub` |
| `script` | runs the Lua config: all functions of the API, shortcuts, transactions, variables |
| `client` | https requests to the remote PCs |
| `native` | hotkeys and window title: `win32` and `linux` with the same functions |
| `rgb` | keyboard lights, own small OpenRGB client |
| `fake-pc` | only for tests: a remote PC on localhost that remembers what it was asked |

See [docs/rust-migration.md](docs/rust-migration.md) for the reasons behind the architecture.

## Adding a function to the Lua API
1. Describe it in `types/hotkey-hub.d.lua`. That's the documentation too.
2. Write an async function in `crates/script/src` (`remote.rs`, `info.rs`, `flow.rs`...) and add it in `register` of the same file.
3. Add a test to `crates/script/tests`.

## Rules
- Required arguments go first, everything optional goes to the last `opts` table. Unknown options are errors.
- Return errors with `?`. No bool results with a separate output.
- `ClientService` has one service per topic with small methods; only `HttpClient` knows the http library.
- Only `delay` waits. No function adds delays or locks on its own.
- Pausing a shortcut drops its future. Anything that must be undone is undone in `Drop`.
