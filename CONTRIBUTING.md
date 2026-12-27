# Contributing

Thank you for your interest in contributing! This guide will help you set up your development environment and understand the contribution process.

## Prerequisites:
You need CMake, Yarn, Node.js version 24 (or nvm), and a proper C/C++ compiler toolchain for your platform.

## Windows
- [Visual C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/). If you installed Node.js with the installer, you can install these when prompted.
- An alternate way is to install the [Chocolatey package manager](https://chocolatey.org/install) and run `choco install visualstudio2017-workload-vctools` in an Administrator PowerShell
- If you have multiple versions installed, you can select a specific version with `npm config set msvs_version 2017` (Note: this will also affect `node-gyp`)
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

- Clang
- Ninja or Make (Ninja will be picked if both present)
- Node.js version 24 or [nvm](https://github.com/nvm-sh/nvm)
- [Yarn](https://yarnpkg.com/)

```bash
brew install cmake nvm yarn
```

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
- **Visual Studio 17 2020** generator for **Windows**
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

# Development rules


## Architecture


## Abort cntroller
Every async operation should support AbortController, so can properly react to pausable/restartable commands

# TODO

## Bugs
- [ ] **Port in `ips` is ignored** (`client/http-client.ts` `executeRequest`): `host` is overwritten before the port is read from it, so `"pc": "192.168.1.5:5000"` gives port `NaN`.
- [ ] **Any variable name that isn't a JS identifier breaks every expression** (`local/evaluate-serivce.ts` `evaluateExpression`): variable names become `new Function` parameters, so `"my-pc"` or `"1st"` in variables.json (or a prompt `name`) makes every `expression`/`if`/`loop`/`print` throw; names with regex characters throw an invalid regex error. Skip non-identifier names.
- [ ] **`shuffle: reverse` doesn't alternate** (`shuffle-local-handler.ts`): `array.reverse()` mutates the config's command list in place and the order state is keyed by the mutated JSON, so runs go `cba abc abc cba ...`. Use `[...array].reverse()`; the `hashString(key)` result is unused.
- [ ] **`transaction: null` swaps delayBefore/delayAfter** (`transaction-local-handler.ts`): `runCommands(preparedInput, null, combDelayBefore, combDelayAfter)` vs signature `(input, tId, combDelayAfter, combDelayBefore)`. `runCommands` and `runTransactions` are duplicates.
- [ ] **Unknown destination error is masked** (`client/http-client.ts` `makeRequest` catch): `getIps()[client].includes(':')` throws `Cannot read properties of undefined` for an unknown (e.g. `$ref`) destination, hiding the real error.
- [ ] **Config inline variables leak into other configs** (`config-service.ts` `parseConfig`): the config's `variables` section is merged into global variables and saved to the variables file on every `setVariable`, so after switching configs they show up in the next one.
- [ ] **Failed reload leaves a mixed state** (`keybinding-service.ts` `reloadShortcuts`): `parseConfig()` replaces config data before `registerShortcuts()` pings clients; if a ping fails, macros/ips/delays are from the new config while shortcuts still run old command lists. The config path is also switched before parsing, so after a failed `reloadConfig` a later `reloadConfig: ""` reloads the broken file.
- [ ] **Local variable scope is wider than documented**: `spawnPromiseChild` passes the same variables object to children, so `assignLocalVariable` inside an `if` stays visible after it, and parallel threads share and overwrite each other's locals. Only a macro call starts a new scope. Decide the intended semantics and align code or description.
- [ ] `runOperation` adds a `transactionGroupsQueue` entry per keypress and never removes it.
- [ ] Transaction ids are 3 random base36 chars; two running operations with the same id on one destination make `startTransaction` think it's "continuing" and skip the lock.
- [ ] `evaluateExpression` calls `.trim()` before the `typeof expr !== 'string'` check, so a non-string gives a TypeError instead of the intended message.

## Documentation

- [ ] README: "Optional Files" and "Variables" say `variables.json`, the default is `variables.jsonc`.
- [ ] README: "Certificates" lists `%APPDATA%/hotkey-hub/key.pem` etc. without `certs/`; default `--cert-dir` is `%APPDATA%/hotkey-hub/certs`.
- [ ] README: "Other Linux distro" says certs can be next to the executable or in the project directory; the code only reads `--cert-dir`.
- [ ] README: schema file is called `json-schema.json` in one place and `jsonc-schema.json` in another; releases publish `json-schema.json`.
- [ ] README: variables example `"destination": "{"$ref": "varName"}"` is invalid JSON, should be `"destination": {"$ref": "varName"}`.
- [ ] README: example config comment says "trigger keyPress + mouseMove", the example only uses `typeText`.
- [ ] README: "Help" says the app exits 1 if a client is unreachable; on Windows it waits for R/Q. On Linux the config dir is `$XDG_CONFIG_HOME` when set.
- [ ] README: document the config `variables` section, `assignLocalVariable`, and config switching (`reloadConfig`, `reloadVariables`, `promptConfig`).
- [ ] CONTRIBUTING: "Visual Studio 17 2020" generator doesn't exist, it's "Visual Studio 17 2022".
- [ ] CONTRIBUTING: there's an Apple setup section, but `getTopDir()` throws "Unsupported platform" on macOS.
- [ ] CONTRIBUTING: Windows toolchain advice is VS2017-era (`visualstudio2017-workload-vctools`, `npm config set msvs_version 2017`) and uses `npm`.
- [ ] CONTRIBUTING: mention `yarn lint` (fails on any warning) and `yarn schema:doc` / `yarn schema:json`.
- [ ] CONTRIBUTING: fill the Architecture section, e.g. how to add a local command: schema file, register in `local-commands.ts` and `schema.ts`, handler in `local.module.ts` chain.
