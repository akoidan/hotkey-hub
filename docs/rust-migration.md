# Rewrite hotkey-hub in Rust, with Lua script configs

> **Status, 2026-12-31:** steps 1-7 are done on Windows. In step 8 the docs, packages and workflows are updated, the old app is still here.
> What's left is in [continue-on-linux.md](continue-on-linux.md).
>
> Built differently than planned: registering a hotkey waits for the hotkey thread directly instead of a `oneshot`,
> variables are saved right away, and there are two more crates for development: `fake-pc` for tests and `api-docs`, which writes the Lua types and `CONFIG.md` from the comments in `script`.

One cargo workspace in `crates/`, built next to `src/`. TypeScript and C++ are deleted only in the last step. What gets sent to the PCs, pause/restart and locks work as today unless this plan says otherwise.

## Decided
- Configs are Lua scripts. Macros are Lua functions; `if`, loops and expressions are plain Lua.
- Everything else is an API we expose: required arguments in order, then an optional `opts` table.
- Variables are Lua variables. Only `persistVariable(name, value)` saves one.
- Converted configs only get functions that were macros in the JSONC. Everything else is written out in the shortcut, even if it repeats, and each config is one self-contained file.

## Still open (I'll use my suggestion unless you object)
1. **Variables file:** becomes plain JSON, `variables.json`, without comments. A file with comments gives a clear error.
2. **Old `.jsonc` configs:** not supported any more; a converter script translates them.
3. **Version:** 4.0.0. The app refuses clients with another major version, so "supported client major = 3" becomes its own constant.
4. **Prompt types:** `select`, `multiselect`, `text`, `password`, `number`, `confirm`. Today there are 12, but your configs only use `select`.
5. **`http-remote-pc-control`:** not touched.

## Config example
Full versions: `types/hotkey-hub.d.lua` (all functions) and `examples/config/lua/` (`login-all`, `tyrs-after-ban-rb`, each self-contained).

```lua
config{ ips = {msi = "192.168.1.2", asus = "192.168.1.3"} }

local pcs = {necro = "msi", ee = "asus"}
comeBackKey = comeBackKey or "f1"   -- keeps the saved value; use a plain local if it may reset

local function press(pc, key, opts)
  opts = opts or {}
  transaction(pc, function()
    if opts.wid then
      focusWindow(pc, opts.wid)
      delay(460, {deviation = 0.4, hugeDelay = 700, hugeDelayChance = 0.2})
    end
    keyPress(pc, key, {holdKeys = opts.holdKeys})
    delay(150)
  end, {priority = 0})
end

shortcut("Alt+F9", "TH come back", function()
  persistVariable("comeBackKey", comeBackKey == "f1" and "f10" or "f1")   -- sets and saves it
  threads(
    function() press(pcs.necro, comeBackKey, {holdKeys = {"alt"}}) end,
    function() press(pcs.ee, comeBackKey, {holdKeys = {"alt"}}) end
  )
end, {behaviour = "pausable"})
```

## API
- Setup: `config{...}` (ips, clientPort, name, rgb, request timeouts), `shortcut(keys, name, fn, opts)`. Both are optional: commands also accept an address instead of a PC name, and a config without shortcuts is a script that runs once and exits.
  - Commands outside of shortcuts run while the config loads. New shortcuts are registered after they finish.
- Flow: `transaction(name, fn, opts)`, `threads(fn, ...)`, `shuffle(policy, fn, ...)`, `delay(ms, opts)`
- Remote: every command is its own function with its own argument types, there is no generic `performOnRemote(name, ...)`. In Rust each one is a separate callback with its own typed `opts` struct.
  - `keyPress(pc, key, opts)`, `typeText(pc, text, opts)`, `setKeyboardLayout(pc, layout)`, `mouseClick(pc, opts)`, `mouseMove(pc, x, y, opts)`, `mouseMoveLeftClick(pc, x, y)`, `focusWindow(pc, wid)`, `focusProcessWindow(pc, pid)`, `setWindowBounds(pc, wid, bounds)`, `launchExe(pc, path, opts)`, `killExeByName(pc, name)`, `killExeByPid(pc, pid)`, `uploadFile(pc, files, opts)`
- Info: also one function each, they return a value: `local w = getActiveWindow(pc)`.
  - `ping(pc)`, `getActiveWindow(pc)`, `getWindow(pc, wid)`, `getPidsByName(pc, name)`, `getWindowsIdByPid(pc, pid)`, `getWindowsIdByMultiplePids(pc, pids)`, `getProcessInfo(pc, pid)`, `getMonitors(pc)`, `getMonitorInfo(pc, mid)`
- App: `persistVariable`, `promptSelect` and one function per other prompt type, `now`, `platform`, `promptConfig`, `reloadConfig`, `reloadVariables`, `print` (goes to our log)
- `try(fn, catch)` is our own, instead of Lua's `pcall`; environment variables come from `os.getenv`; `require` loads shared files next to the config.
- `types/hotkey-hub.d.lua` gives autocomplete and type warnings, replacing `json-schema.json`. `CONFIG.md` is generated from it.

## Crates
11 Nest modules become 5 crates. Lua makes most of `config` and `local` pointless, and the small modules all need the same Lua state and run info.

- `client`: HTTPS requests to the PCs. Same structure as today, see "Layer contracts".
- `native`: hotkeys and OS calls, replaces the C++.
- `rgb`: keyboard lights through OpenRGB.
- `script`: runs the Lua config and exposes the API. Uses `client`.
- `app`: command line, `/reload` server, logger, startup. Wires the others together with plain constructors.

Inside `script`, one file per area:
- `engine.rs`: Lua state, loading and reloading a config, `config{...}`
- `shortcut.rs`: `shortcut`, running, pausing and restarting (from `local`)
- `run.rs`: the small context of a running shortcut (was `asyncstore`), see "Run context"
- `lock.rs`: named locks with priority for `transaction` (was `semaphor`)
- `flow.rs`: `transaction`, `threads`, `shuffle`, `delay` and the random deviation (was `random`)
- `remote.rs`, `info.rs`: one callback per command (were `remote` and `get-info`)
- `upload.rs`: finds the files for `uploadFile`
- `prompt.rs`, `variables.rs`: prompts; `persistVariable` and `variables.json`

Deleted, Lua does it: zod command types, `macro`, `expression`, `if`, `loop`, `try`, `$ref` resolution, `EvaluateService`, the handler chains.

`script` doesn't know about `native` or `rgb`. `app` tells it which keys were pressed, and passes shortcut started / finished / failed on to `rgb`.

## Architecture
### Commands
No chain of responsibility: the Lua function name already picks the callback. Every command is a plain typed async function, with no trait or class. A wrong type, key or unknown option fails before it runs.

```rust
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct KeyPressOpts { hold_keys: Option<OneOrMany<Key>>, duration: Option<u32>, duration_deviation: Option<f64> }

async fn key_press(ctx: Ctx, (pc, key, opts): (Pc, OneOrMany<Key>, Opts<KeyPressOpts>)) -> Result<()> {
    ctx.client.keyboard.key_press(&pc, &opts.into_request(key)).await
}

pub fn register(api: &Api) -> Result<()> {
    api.add("keyPress", key_press)
}
```

- `api.add` is the one shared place. For every command it stops right away if the shortcut was paused (also in the middle of a request or delay), logs the call with its run id, and adds the config file and line to errors.
- `Ctx` replaces injection: HTTP client, locks, variables, and the current run (id and stop signal).
- `transaction`, `threads` and `shuffle` are registered the same way; they receive Lua functions and call them.

### Layer contracts
Where a layer still exists, it keeps the same objects, method names and parameters as in TypeScript (in snake_case). A caller only passes what's specific to the call.

`client` keeps its three levels:
- `ClientService`: only holds the 6 services: `app`, `keyboard`, `monitor`, `mouse`, `process`, `window`.
- One service per file, one line per endpoint: the PC, the payload, nothing else.
- `HttpClient` (was `FetchClient`): `get`, `post`, `patch`, `delete`. The only file that knows about `reqwest`. It looks up the address and port, adds certificates, the `x-request-id` header and the timeout, logs, parses the answer and formats errors.

```rust
pub struct ClientService {
    pub app: AppService,
    pub keyboard: KeyboardService,
    pub monitor: MonitorService,
    pub mouse: MouseService,
    pub process: ProcessService,
    pub window: WindowService,
}

impl MouseService {
    pub async fn click(&self, client: &str, payload: &MouseClickRequest) -> Result<()> {
        self.http.post(client, "/mouse/click", payload).await
    }
}
```

- The request id isn't a parameter. It's a `tokio::task_local!` in `client`, set by `script` when a run or thread starts, like `AsyncLocalStorage` today. So `client` doesn't depend on `script`.
- Stopping needs no code in `client`: `api.add` drops the call, and that cancels the request.
- Only `ping` and `create_process` take a timeout, because only they use their own. The rest use `httpRequest` from `config{...}`.

Other layers that stay the same:
- `native`: `register_hotkey(key, modifiers)`, `unregister_hotkey(id)`, `cleanup_hotkeys()`, `set_window_title(title)`. The callback becomes a channel.
- `rgb`: `setup()`, `update_color(shortcut, state)`, `teardown()`. Same connection and key states.
- `lock.rs`: `start_transaction(group, id, priority)`, `finish_transaction(group, id)`.
- `shortcut.rs`: `run_shortcut(shortcut)` and `reload_shortcuts()`. A reload keeps hotkeys that are still in the new config registered.

### Run context
Today every command, loop step, `if` branch and macro gets its own `AsyncLocalStorage` copy. That goes away:
- **Variables** (`VARIABLES`): dropped. Macro arguments are Lua function arguments and `local`s, so two running shortcuts can't mix them up.
- **Ids per command** (`c=1`, `l=0`, `i=0`, `m=...`): dropped. Log lines have the config line number instead.

What stays is one `tokio::task_local!`, set in three places only: when a shortcut starts, for each function of `threads`, and inside `transaction`.
- run id, like `F9=k3f-th=0-t=msi`: logs and the `x-request-id` header
- locks held by this run, so a nested `transaction` with the same name doesn't wait for itself
- stop signal: to end the run, and to close an open prompt, which is on another thread

### Key press
1. `native` sends the hotkey id to `app`, which passes it to `script`.
2. `script` applies pausable / restart / group rules and starts a run. `rgb` turns the light on.
3. The Lua function runs. Each API call goes through `api.add`, then `client`, then to the PC.
4. The run finishes or fails. `rgb` turns the light off or red.

### Threads
- **Main thread:** everything except the threads below. Lua, shortcuts, HTTP, locks, OpenRGB and the `/reload` server are async tasks on single-threaded tokio (`current_thread` + `LocalSet`), like Node today. Lua's `threads(...)` are tasks too, not OS threads.
- **Hotkey thread, one for the whole app:** the OS call that waits for keys blocks. It only sends hotkey ids to the main thread through a channel, and never touches Lua.
  - Windows: hotkeys must be registered on the same thread that waits for them. The main thread sends "register / unregister" through a channel, wakes it with `PostThreadMessage`, and gets the result back through a `oneshot`. It sleeps in `GetMessage`, no 100 ms polling.
  - Linux: one X connection for all hotkeys, sleeping in `wait_for_event`. Today every hotkey has its own thread and X connection.
- **Prompt thread:** only while a prompt is open (`spawn_blocking`).
- `mlua` is used without its `send` feature, so touching Lua from another thread doesn't compile.
- **Upload thread, one for each `uploadFile`:** encrypting a big file takes long, and key presses would wait for it. It ends when its shortcut is stopped.
- Nothing on the main thread may block: no `std::thread::sleep`, no blocking file or network calls while shortcuts run.

## Library replacements
- NestJS HTTP → `axum`; `https` + Agent → `reqwest` with `rustls`; yargs → `clap`
- Promises, timers → `tokio`, single-threaded like Node; AbortController → `CancellationToken`; AsyncLocalStorage → `tokio::task_local!`
- `new Function` → `mlua` (Lua 5.4, compiled in, async on); zod → `serde` for `opts`; zod2md → our own generator
- ajv → not needed; jsonc-parser → dropped, `serde_json` reads and writes `variables.json`; cli-color + logger → `tracing` with our own formatter
- prompts → `requestty` (MIT). It takes our own key reader (`EventIterator`), so a pause can close an open prompt; `inquire`, `dialoguer` and `cliclack` block on the keyboard with no way to stop them.
  - The reader polls `crossterm` every 50 ms and checks the stop signal. Prompts run in `spawn_blocking`, so other shortcuts keep running.
  - Set `on_esc(OnEsc::Terminate)`: Esc is ignored by default. Only one prompt at a time, as today.
- N-API C++ → `windows` and `x11rb`
- OpenRGB → our own small client on tokio sockets, one for Windows and Linux: connect, list devices, set mode, set colors, notice a disconnect. Always asks for protocol 3, so the same code reads devices from old (5) and new (6) OpenRGB.
  - Not used: `openrgb2` (GPL-2.0, this repo is MIT), `openrgb-session` (protocol 6 only, brand new).
  - Look LEDs up by name after every connect: their order changes between OpenRGB versions.
- jest → `cargo test` with tokio's paused clock
- OpenAPI generator → dropped. The client is 18 small hand-written functions with `serde` structs in `client`. `openapi.json` is only a reference while writing them, and is deleted with the TypeScript. The step 7 diff against the old client catches a wrong path or field name.
- esbuild, SEA, postject, cmake-js → gone

## Issues you will face
**You're right about ABI:** the N-API layer disappears and only OS calls remain.

From script configs:
- **Less is checked at startup.** Syntax, `config` and `shortcut` calls are. A wrong key inside a function fails only when that line runs. Editor types catch wrong keys, values and missing arguments, but not a misspelled option name like `{holdKey = "alt"}`; Rust rejects that when it runs.
- **Global variables are shared** by all running shortcuts and threads, and reset on config reload unless persisted. Use `local` for anything belonging to one run.
- **`try` could swallow a pause.** So a pause isn't an error: the whole run is dropped, and the script is never resumed. Locks and prompts clean up when dropped.
- **A loop with no API call freezes the app.** An instruction hook will stop it.
- **Log ids lose macro names.** They come from API calls: `F9=k3f-th=0-t=msi`. Errors gain the config file and line number.

From Lua:
- **`0` and `""` are true**, arrays start at 1, and misspelled names are `nil`. The converter handles the first two.
- **`x or default` breaks for `false`.**
- **`{}` can be a list or an object, and `10 / 2` is `5.0`.** Both are fixed up before JSON is sent.

From Rust:
- **Dropping a future cancels it silently.** Transaction locks must release through a drop guard, or an abort can block a PC's queue forever.
- **One failed thread inside `try`:** the others keep running, as they do today. The usual Rust join would kill them.
- **Run ids don't follow spawned tasks.** Every spawn must pass them on.
- **TLS:** skipping the host name check, as today, needs a custom verifier. Rustls also rejects old v1 certificates; the ones on this PC are v3. The system proxy gets turned off in `reqwest`.
- **Hotkeys:** polling (100 ms on Windows, 10 ms on Linux) becomes blocking waits. Linux hotkeys fail while Num Lock is on; I'll fix that too.

## Steps
1. Workspace with the 5 crates, CI, logger. Install `rustup` with the MSVC toolchain (this PC has Chocolatey's GNU build). Then a small proof in `script`: `keyPress` (fake), `delay`, `threads`, `transaction` and pause running from a Lua file. It's the riskiest part, so it goes first.
2. `script`: engine, `config`/`shortcut`, variables file, doc generator. `types/hotkey-hub.d.lua` is the contract; a test checks that Rust matches it.
3. `client`, then `remote.rs` and `info.rs` in `script`, tested against a fake mTLS server.
4. The rest of `script`: locks with priority, `shuffle`, groups, prompts. Rewrite the pause, restart and lock tests from `scenarios.spec.ts` in Lua first.
5. `native` and `rgb` for Windows and Linux, then `app`: CLI, `/reload`, the R/Q retry prompt.
6. Converter in Node: macros become functions, `$ref` becomes a variable, `assignVariable` becomes a plain assignment. It uses `persistVariable` only if the variable isn't in the config's own `variables`, since those reset on every load anyway. Run it on the 22 configs in `examples/config`; anything it can't translate is listed, not guessed.
7. Compare: old build on the `.jsonc` configs, new build on the converted ones, same fake server, diff the requests.
8. Update release, deb, AUR, README and CONTRIBUTING; delete TypeScript, C++, yarn files, `openapi.json` and `json-schema.json`.

Done when: every existing test is ported or listed as no longer applicable (macro schemas, `$ref`), the step 7 diff is clean, and you've tried real hotkeys on Windows and X11.
