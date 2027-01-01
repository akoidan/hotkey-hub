# Contributing

## Prerequisites
- [Rust](https://rustup.rs/), stable
- A C compiler for Lua: Visual Studio Build Tools with "Desktop development with C++" on Windows, `gcc` on Linux, `xcode-select --install` on macOS
- X11 on Linux

### Arch Linux
```bash
sudo pacman -S rustup gcc xdotool xorg-server-xvfb
rustup default stable
```

## Commands
```bash
cargo run -- --config-file my.lua            # run the app
cargo test --workspace                       # on Linux needs X: xvfb-run cargo test --workspace
cargo test -p hotkey-hub -- --ignored        # presses a hotkey on this PC and checks that it arrives
cargo clippy --workspace --all-targets       # must have no warnings
cargo fmt
cargo build --release                        # target/release/hotkey-hub
cargo run -p api-docs                        # types/hotkey-hub.d.lua and CONFIG.md from the Rust source
```

## Crates
| Crate | Job |
|---|---|
| `app` | command line, startup, pairing, connects the other crates. The binary is `hotkey-hub` |
| `script` | runs the Lua config: all functions of the API, shortcuts, transactions, variables |
| `client` | requests to the remote PCs over HTTPS or iroh, and pairing with them |
| `identity` | keys, IDs, fingerprints and the one-time password. http-remote-pc-control has a copy, both must calculate the same |
| `native` | hotkeys and window title: `win32`, `linux` and `macos` with the same functions |
| `rgb` | keyboard lights, own small OpenRGB client |
| `api-docs` | dev tool: writes the Lua types and `CONFIG.md` from the source of `script`. `crates/app/build.rs` uses it to put the types into the app |
| `fake-pc` | only for tests: a remote PC on localhost that remembers what it was asked |

`script` doesn't know about `native` or `rgb`. It has a `Host` trait, and `app` implements it with the real hotkeys and lights. Tests use a fake one.

## How it works
### Connections

There is no CA: both apps save the public key of the other one. [The decision](docs/adr/0001-connect-pcs-with-iroh.md) explains why, and how iroh is used.

```mermaid
sequenceDiagram
    actor User
    participant Hub as hotkey-hub
    participant Relay as iroh lookup and relay
    participant PC as http-remote-pc-control

    PC->>Relay: Online with the ID key and the permanent key
    Note over Hub,PC: Pairing, once
    alt By address
        Hub->>PC: HTTPS
    else By ID
        Hub->>Hub: Calculate the ID key from the ID
        Hub->>Relay: Find the ID key
        Relay->>PC: Connect through the relay
    end
    Hub->>PC: POST /connect, with its permanent key
    opt oneTimePassword is on
        PC-->>User: Show 6 digits
        User->>Hub: Type them
        Hub->>PC: POST /connect/password
    end
    Hub->>PC: POST /connect/accept
    opt autoAccept is off
        PC->>User: main-pc [9FTA-M4XC-7KQD], Accept?
        User-->>PC: Accept
    end
    PC->>PC: Save allowed/main-pc.pub
    PC-->>Hub: ID and permanent public key
    opt oneTimePassword is off
        Hub->>User: Does it show P2XW-7HJD-5VNE?
        User-->>Hub: Yes
    end
    Hub->>Hub: Save pcs/K7QM-2XRD.pub

    Note over Hub,PC: Every command
    alt By address
        Hub->>PC: HTTPS, a new connection every time
    else By ID
        Hub->>Relay: Find the permanent key from pcs/K7QM-2XRD.pub
        Relay->>PC: Connect through the relay, it stays open
        Hub-->>PC: Switch to a direct connection if NAT allows it
    end
    Note over Hub,PC: Both prove their permanent keys
    Hub->>Hub: Stop if the key of the PC isn't in pcs
    Hub->>PC: POST /keyboard/key-press
    alt Key of hotkey-hub is in allowed
        PC-->>Hub: 204
    else
        PC-->>Hub: 401
    end
```

The relay is one of iroh's public servers. It only forwards encrypted data, so it can't read or change commands. Without internet, or with `"iroh": false`, only addresses work.
### A key press
1. `native` sends the id of the hotkey to `app`, which passes it to `script`.
2. `script` applies `behaviour` and `groupWith`, then starts a run. `rgb` turns the light on.
3. The Lua function runs. Every command goes through `Api` in `api.rs`, then `client`, then to the PC.
4. The run ends. `rgb` turns the light off, or red if it failed.

### Threads
- **Main thread:** Lua, shortcuts, requests, locks and OpenRGB. They are async tasks on single-threaded tokio. Lua's `threads(...)` are tasks too, not OS threads.
- **Hotkey thread:** waits for keys, because that OS call blocks. On Windows a hotkey must be registered on the thread that waits for it, so the main thread sends requests to it. macOS works the same way.
- **Prompt thread:** only while a prompt is open.
- **Upload thread:** one for each `uploadFile`. Encrypting a big file on the main thread would delay key presses.
- **Two iroh threads:** only if a PC is used by its ID. They keep the connection to it open.

### Context of a run
`Run` in `run.rs` is a `tokio::task_local!`. It's set when a shortcut or a config starts, for each function of `threads`, and inside `transaction`. It has:
- the id, like `F9=k3f-th=0-t=msi`. It's in the logs and in the `x-request-id` header
- the transactions it's in, so a nested one with the same name doesn't wait for itself
- the tasks of `threads`, they end with the shortcut

### Reload
The new config is loaded completely before anything changes. If it fails, the old one keeps working. Hotkeys that are in both configs stay registered.

## Adding a function to the Lua API
1. Write an async function in `crates/script/src` (`remote.rs`, `info.rs`, `flow.rs`...) and add it in `register` of the same file.
2. Describe it with `///` comments: the function, and every field of its `opts` struct. Names and types come from the code.
   Arguments that need an explanation go to a list, see `crates/api-docs/src/lib.rs`:
   ```rust
   /// Focuses the first window of a process.
   ///
   /// # Arguments
   /// * `pid` - Process id
   async fn focus_process_window(ctx: Ctx, (pc, pid): (Pc, i64)) -> Result<()> {
   ```
3. Run `cargo run -p api-docs` to get new `types/hotkey-hub.d.lua` and `CONFIG.md` for your editor. Don't commit them: the release workflow generates and uploads them.
4. Add a test to `crates/script/tests`.

## Rules
- Required arguments go first, everything optional goes to the last `opts` table. Unknown options are errors.
- Return errors with `?`. No bool results with a separate output.
- `ClientService` has one service per topic with small methods; only `HttpClient` knows the http library.
- Only `delay` waits. No function adds delays or locks on its own.
- Pausing a shortcut drops its future. Anything that must be undone is undone in `Drop`. A pause isn't an error, so `try` can't catch it.
- Nothing on the main thread may block: no `std::thread::sleep`, no slow file access. Use `spawn_blocking`.
- A new task doesn't inherit the context of the run. Start it inside `Run::scope` or `client::with_request_id`.
- Convert Lua values with `to_lua` and `to_json` from `variables.rs`. They handle `nil`, whole numbers like `5.0`, and tables that can be a list or an object.
- There is no CA. Both sides compare the public key of the connection with their saved ones, and ignore names and dates of certificates. See [the decision](docs/adr/0001-connect-pcs-with-iroh.md).
- Look up LEDs by name: their order isn't the same in all OpenRGB versions.
- `SUPPORTED_CLIENTS` in `engine.rs` has the major versions of http-remote-pc-control that work. Others are refused.
