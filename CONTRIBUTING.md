# Contributing

Thank you for your interest in contributing! This guide will help you set up your development environment and understand the contribution process.

## Prerequisites:
You need CMake, Yarn, Node.js version 24 (or nvm), and a proper C/C++ compiler toolchain for your platform.

## Windows
- [Visual Studio 2022 Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the "Desktop development with C++" workload. If you installed Node.js with the installer, you can install these when prompted.
- An alternate way is to install the [Chocolatey package manager](https://chocolatey.org/install) and run `choco install visualstudio2022buildtools visualstudio2022-workload-vctools cmake -y` in an Administrator PowerShell
- [CMake](https://cmake.org/download/)
- Node.js version 24 or [nvm](https://github.com/nvm-sh/nvm)
- [Yarn](https://yarnpkg.com/)

## Linux
- GCC
- Ninja or Make (Ninja will be picked if both present)
- X11 or Wayland with X11 libs api.
- Node.js version 24 or [nvm](https://github.com/nvm-sh/nvm)
- [Yarn](https://yarnpkg.com/)

### Arch Linux
```bash
sudo pacman -S xcb-util-wm nvm yarn cmake g++
```
### Ubuntu

```bash
apt-get install libx11-dev libxtst-dev libxcb-ewmh-dev libxcb1-dev cmake g++ make
```
## Apple

macOS is not supported: the app exits with `Unsupported platform` on startup, and native sources exist only for Linux and Windows (`src/native/linux`, `src/native/win32`).

## Run in dev mode

To build the client you need

```sh
nvm use 24 # If you already have node 24, skip it. Also do not use node 25, it has broken SEA
yarn # install dependencies
yarn cmake # builds native c++ modules 
yarn start # starts a nestjs server 
```

## Debugging Native .cc files

If you want to debug native Node.js modules you need to build the module in **Debug mode**.

## 1. Build the Native Module
Run:
```bash
yarn cmake:debug
```  
This command already builds the native module in Debug mode.

## 2. Start and Attach the Debugger
- Start your app with:
  ```bash
  yarn start
  ```
- Attach to a remote process using your favorite (c++) IDE debugger, see the IDE options below

## IDE

### CLION
For .cc (c++) you can use CLion for syntaxt support and debugging. However Clion debugger would only work on Linux. On **windows CLion  debugger won't work**, since CLion cannot properly work with `cl.exe` windows compiler, which emits source info to a different file. You can still use Clion for syntaxt higlight on windows thought .

**Steps:**
1. Go to **Settings → Build, Execution, Deployment → CMake**.
2. Add a new configuration.
3. Toolchain:
- **gcc** for Linux
- **Visual Studio** for Windows and
4. Generator:
- **ninja** generator for **Linux**
- **Visual Studio 17 2022** generator for **Windows**
5. Build directory: Select `build`
6. CMake options: Add the following options (change the path to project path). It should be absolute path.

```cmake
-DCMAKE_CXX_FLAGS="-IC:\hotkey-hub\node_modules\node-api-headers\include -IC:\hotkey-hub\node_modules\node-addon-api"
```
For debugging do
 - Launch nodejs process
 - Run (from top menu) -> Attach to process ->  Find nodejs process here

Note it should be nodejs process, not the parent yarn process that started nodejs


### Visual Studio

Don't confuse it with VSCode, Visual Studio is required to syntaxt highlight debug .cc (c++) files
In order to generate VisualStudio project do:
```ps1
yarn clean
yarn cmake-js configure -G "Visual Studio 17 2022"
```

Open `build`  directory in Visual Studio as a project.
You should be able to modify file and get proper syntaxt highlight.

For debugging do
- Launch nodejs process. E.g. `yarn start`
- Debugging (from top menu) -> Attach to process ->  Find nodejs process here. E.g. filter all process by `node` and find `node -r tsconfig-paths/register -r ts-node/register src/main.ts`.

### Webstorm/VSCode

The use is straightforward, typecript language service should automatically pull all .ts file info and syntaxt highlight.

Note it should be nodejs process, not the parent yarn process that started nodejs

## Testing
There are Node.js tests only in this project.

```bash
yarn test
```

## Other commands

```bash
yarn lint          # eslint on src, fails on any warning
yarn autoformat    # eslint --fix on src
yarn schema:json   # generates json-schema.json from zod schemas
yarn schema:doc    # generates CONFIG.md from zod schemas
```

# Development rules

- Use `yarn` for everything (`yarn test`, `yarn lint`, `yarn schema:doc`), not `npm run` / `npx`.
- Import with the `@/` alias (`@/local/...`), also in tests. Relative imports are only for files outside `src` (e.g. `package.json`).
- Prefer composition over inheritance. Don't add a base class only to share a few lines between handlers: duplicate the code instead. E.g. `ReloadConfigLocalHandler`, `ReloadVariablesLocalHandler` and `PromptConfigLocalHandler` each have their own `setKeyBindingService` / guard on purpose.
- Prefer one strict schema per command over one schema with optional fields. E.g. reload is 3 commands (`reloadConfig`, `reloadVariables`, `promptConfig`), not one command with optional keys. "Exactly one of" is a `z.union` of strict objects (see `expression` with `assignVariable` | `assignLocalVariable`).
- `.describe()` on a union shows up in `CONFIG.md`; `.refine()` / `.superRefine()` checks are not reflected in `json-schema.json`, so editors won't show them.
- Report errors by throwing (TS and C++), never with a bool return value plus an out-parameter.
- `yarn lint` must pass with zero warnings. Typecheck tests too: `tsconfig.json` includes `tests/`.

## Architecture

Every command of a combination is passed to a chain of handlers ([chain of responsibility](https://refactoring.guru/design-patterns/chain-of-responsibility)).
Each handler checks with `canHandle` if it recognizes the command (usually by a unique key, e.g. `'loop' in command`) and either executes it or passes it to the next one.
Handlers that run nested commands (if, loop, threads, macro, ...) pass them to `startChain`, the beginning of the chain.

### Adding a new local command
1. Create a zod schema in `src/config/types/local/<name>-local-command.ts`. Use `.strict()` and a unique key, so it can't be confused with other commands. Add `.describe()` to every field, it ends up in `CONFIG.md` and `json-schema.json`.
2. Register it in `src/config/types/local/local-commands.ts` (`localCommandSchema` union and exports) and in `src/config/types/schema.ts`.
3. Create a handler in `src/local/implementation/<name>-local-handler.ts` extending `BaseLocalHandler`, implement `canHandle` and `execute`.
4. Add the handler to `localHandlers` in `src/local/local.module.ts`. The order there is the order of the chain.
5. Add a test to `tests/local-service.spec.ts` (single command) and/or `tests/scenarios.spec.ts` (how it behaves inside real combinations), and run `yarn schema:doc` to check the generated documentation.

Handlers that need `KeybindingService` (reload / promptConfig) get it via `setKeyBindingService` from `LocalModule`'s constructor, because injecting it directly would be a circular dependency. Tests must call `setKeyBindingService` on each of them.

### Combination run (async context)
- `SemaphorService.runOperation` starts every key press in its own `AsyncLocalStorage` store with `COMB_KEY` (run id, e.g. `end=k3f`), `ABORT_CONTROLLER` and `VARIABLES` (locals of this run).
- `spawnPromiseChild` creates a child store for nested commands. It reuses the same abort controller and the **same** `VARIABLES` object: nested blocks (if, loop, try, threads) see and change the parent's locals. Only a macro call starts a new `VARIABLES` object.
- Run ids get longer with nesting (`end=k3f-c=0-l=1-c=0=d=x2a`), which is what you see in logs. The part before the first `-` is the run.

### Variables
- Global variables: `variables.jsonc` (or `--variables-file`) merged with the config's `variables` section (config wins per top-level key), plus everything assigned by `assignVariable`, `get` commands and `prompt`. They are saved back to the variables file, so they survive restarts and config switches. Inline config variables persisting into other configs is intentional.
- Exception: `delays` (request timeouts `httpRequest`/`httpRequestInit`) always come from the loaded config, or defaults if it has none. `delays` saved in the variables file are ignored on purpose.
- In expressions, variables named like JS keywords (`var`, `function`, ...) are renamed internally, so they still work.
- Local variables: `assignLocalVariable`. Visible for the rest of the run (or macro call), including nested blocks and threads. Not saved. Macros don't see the caller's locals, and their locals are gone after they return.
- Resolution order for `{"$ref": "x"}`: locals, then config/global variables, then environment variables. Paths are allowed: `pcs[1]`, `pc.name`.
- In expressions (`expression`, `if`, `loop`, `print`) variables are used by name directly.

### Expressions
Expressions are JavaScript, evaluated with `new Function` (`EvaluateService`): `expression`, `if`, string `loop`, `print`, `$ref` paths (`pcs[1]`) and `rgb.keyMapFn`. Real configs rely on it (ternaries, `.map`, regex, object literals). Open decision: replacing JS with Lua (e.g. for a Rust rewrite). That changes the syntax of every config, so `examples/config` and the docs would have to be migrated together.

### Delays
- Only the `delay` command waits: `{"delay": 500, "deviation": 0.2, "hugeDelay": 700, "hugeDelayChance": 0.03, "hugeDelayDeviation": 0.5}`. Every field can be a `$ref`; `delay` can also reference a variable with a whole delay object. Configs keep their random delay in a `globalDelay` variable (`{"delay": {"$ref": "globalDelay"}}`) so a shortcut can change it at run time (Alt+PageUp/PageDown change `globalDelay.delay`). Remote commands, macros and combinations don't wait on their own (`delayBefore`/`delayAfter` and the global `beforeCommand`/`afterCommand`/`*Deviation` were removed).
- All deviations are fractions 0..1 (0.4 = ±40%), also `durationDeviation` for `keyPress` duration.
- The `delays` section only holds request timeouts (`httpRequest`, `httpRequestInit`).

### Transactions and locks
- Remote commands don't lock anything: two combinations can send to one PC at the same time.
- A `transaction` block holds a lock named by its `transaction` value for all its commands, including delays, so other transactions with that name can't get in between. Waiting transactions queue up in `SemaphorService.transactionGroupsQueue`, ordered by `priority` (lower first, same priority FIFO).
- To keep a PC busy while waiting (e.g. `keyPress` then `delay`), name the transaction after the PC (`"transaction": {"$ref": "destination"}`). Configs do this in one macro per remote command. A command outside any transaction isn't locked by it.
- A nested transaction gets the parent transaction id (`ExecuteOptions.tId`), so a nested one with the same name continues the lock instead of waiting for itself.
- `runOperation` adds a `transactionGroupsQueue` entry on every key press and never removes it. Known and kept on purpose, it's been working for a long time.
- The lock is always released in `finally`, also on failure.

### Prompts
- All prompts share stdin/stdout, so `PromptService` allows only one prompt at a time. A command asking for a prompt while another one is open is aborted with "prompt from X is already in progress".
- `promptConfig` lists the configs from the `configPath` variable (every loaded config is added there).
- `reloadConfig: ""` / `reloadVariables: ""` reload the current file: an empty path keeps the current one.

### Shortcuts and clients
- A shortcut is identified case-insensitively with its modifiers sorted: `Alt+Shift+1` and `shift+alt+1` are the same OS hotkey. Duplicate checks and re-registering on reload both use this. On reload, a shortcut that is still there keeps its OS hotkey and gets its new commands.
- On start and reload every client is pinged first (`delays.httpRequestInit`). Only the major version must match the app's. A client without a version counts as 1.x.x.
- A port in `ips` (`"pc": "10.0.0.2:5001"`) wins over `clientPort`. Requests carry the run id as `x-request-id`. `launchExe` uses `waitTimeout + 1s` as the request timeout.

## Abort controller
Commands are either **atomic** or **composite**:
- **Atomic** commands can't contain other commands: every `performOnRemote`, every `get`, `delay`, `expression`, `print`, `prompt`, `promptConfig`, `reloadConfig`, `reloadVariables`, and waiting for a transaction lock.
- **Composite** commands only run other commands: `loop`, `if`, `threads`, `transaction`, `try`, `shuffle`, `macro`.

Every atomic operation has to be async and support the combination's `AbortController`: when the signal fires, it rejects with the abort reason. That's why pause/restart works: composite commands have no abort logic at all. We don't break the loop, we break inside the atomic operation that is running. Its rejection then propagates up through every composite command, like any other error, and stops the whole combination.

So a new atomic command must be cancellable, and a new composite command must not swallow errors (or must rethrow aborts, see below).

- Pause/restart calls `controller.abort(ABORTED_BY_USER)`. `runLoop` logs errors containing `ABORTED_BY_USER` as "Stopped", anything else as an error, so keep the reason in the message: `throw Error(String(signal.reason))`.
- **A listener added after abort never fires.** Anything that waits must check `signal.aborted` before adding an `abort` listener, or it will wait forever.
- **Every `catch` must rethrow when aborted.** Otherwise a pause is treated as a normal error: `try` runs `catch`, `ping` returns `false` and the combination continues. Pattern:
  ```ts
  } catch (e) {
    if (signal.aborted) {
      throw e;
    }
    // handle real error
  }
  ```
- `finally` blocks of `try` don't run when the combination is aborted.
- Remove abort listeners and clear timers in `finally`, also on failure (see `FetchClient.makeRequest`), otherwise they leak in looping combinations.
- A loop with no commands (or `loop: 0`) exits right away: with nothing atomic inside, an infinite one would never give control back.
- Loops of local-only commands never reach an http request or a delay, so nothing gives control back to the event loop: timers, http responses and hotkeys (incl. pause) never run and the app freezes. `EvaluateService.evaluateExpression` yields with `setImmediate` (not `setTimeout(0)`: that's clamped to >= 1 ms, ~15 ms on Windows) and checks the abort signal, so every `expression` / `if` / `print` / string `loop` is a yield point.

## Testing

- `tests/local-service.spec.ts`: one command at a time, checks the payload sent to the mocked client.
- `tests/scenarios.spec.ts`: end-to-end scenarios built like real configs (second press behaviours, `groupWith`, transactions, threads, macros at run time, delay command, locks, config switching, RGB). Its `keyPress` mock behaves like the http client: takes 2 ms and rejects on abort. That's what makes pause/restart testable. Calls are recorded with their run id, so you can tell which run sent what.
- `tests/config-validation.spec.ts`: what a config file may contain (schemas, shortcuts, delays, variables merge, error messages, saving the variables file). `tests/config-service.spec.ts`: older config loading tests, macro variable schemas.
- `tests/keybinding-service.spec.ts`: registering OS hotkeys, re-registering on reload, client version check.
- `tests/http-client.spec.ts`: requests to clients (host/port, timeouts, errors, abort). `tests/prompt-service.spec.ts`: one prompt at a time. `tests/rgb-service.spec.ts` / `tests/openrgb.spec.ts`: key lights, `keyMapFn`.
- `tests/private-config.spec.ts`: runs every combination of every config in `examples/config` (only "doesn't throw"). Off by default, run with `RUN_PRIVATE_TEST=1 yarn test`. Config-switching commands are stubbed there, since they would reload the config under test.
- Run with `--forceExit` and a timeout when touching loops, a broken abort makes a test hang: `timeout 300 yarn jest --forceExit`.
- Delays: `SET_TIMEOUT_TOKEN` is replaced with an instant timer. Record the requested ms there to test delays without waiting.
- When adding a test for a bug, check it fails without the fix (revert the fix temporarily).
- A bug found but not fixed yet gets an `it.failing` test with a `// KNOWN BUG: ...` comment explaining it. It passes while the bug exists and fails once it's fixed: then flip it to `it`. `grep -rn "KNOWN BUG" tests` lists them.

## Known issues
Open bugs are tracked in [GitHub issues](https://github.com/akoidan/hotkey-hub/issues), e.g.:
- #67 variable names that aren't JS identifiers break every expression
- #68 a failed reload leaves a mixed state (new macros/ips, old shortcuts)
- #69 local variable scope is wider than documented (shared with nested blocks and threads)
- #70 3-char random transaction ids can collide and bypass the transaction lock


## TODO add file transfer