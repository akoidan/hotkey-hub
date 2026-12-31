# Continue on Arch Linux

Context for Claude. Read this, then `docs/rust-migration.md` (decisions and architecture) and `CONTRIBUTING.md` (commands).

## State
hotkey-hub is rewritten from NestJS + C++ to Rust, and `.jsonc` configs became Lua. Everything was built and run **only on Windows**.

Works on Windows, checked by tests with fake PCs: the Lua API, pause / restart / groups, transactions, prompts (simulated keys),
variables, `/reload`, a real `Ctrl+F23` press that reaches a fake PC.
All 22 example configs send the same requests as the old app, apart from one shortcut that was broken before.

Not checked anywhere: real remote PCs, keyboard light colors, prompts typed by hand.

## To do on Linux
1. `sudo pacman -S rustup gcc xdotool xorg-server-xvfb && rustup default stable`
2. `xvfb-run cargo test --workspace`. `native` and `rgb` passed `cargo check` for Linux; `client`, `script` and `app` were never compiled for it.
3. In a real X session: `cargo test -p hotkey-hub -- --ignored` presses `Ctrl+F23` with `xdotool`.
4. By hand: hotkeys with Caps Lock and Num Lock on, a prompt in the terminal, pause while a prompt is open, `systemctl --user stop`.
5. OpenRGB: start its server and check the colors while a shortcut runs, after it ends and after it fails.
6. Packages: build `packages/arch/PKGBUILD` locally. The GitHub workflows were rewritten but never ran.

Linux code: `crates/native/src/linux`. Everything else is shared, apart from a few `cfg!(windows)` in `crates/app`.

## Left to do on any OS
- Delete the old app after the user has tried the new one: `src`, `tests`, `client`, `package.json`, `yarn.lock`, `*.config.*`, `tsconfig*`,
  `CMakeLists.txt`, `native.js`, `nest-cli.json`, `sea-config.json`, `openapi.json`, `json-schema.json`, `packages/config.jsonc`.
  `scripts/jsonc-to-lua.js` uses `acorn` and `jsonc-parser` from `node_modules`.

## Files that git doesn't bring
`examples` is a separate private repo, and `examples/config/lua` isn't committed there. The certificates and `variables.json` are in the config folder of the app.
Configs contain passwords: never print them or copy them into this repo.

## How the user wants it
- Short, plain answers. No unexplained words or extra helpers.
- Configs only have functions that were macros before. Duplicated code is fine, one file per config.
- Layers keep the same objects and methods as in the TypeScript version.
- Commit only when asked.
