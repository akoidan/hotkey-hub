# Test gaps per command (from CONFIG.md)

## Bugs found while checking (fix first, then test)
- [ ] `delayBefore` / `delayAfter` with `{"$ref": ...}` on remote commands is not resolved: `CommandLocalHandler` passes the raw `input.delayBefore` instead of the resolved one, so the timer gets an object and waits ~1 ms. Used in 6 configs: `delayAfter: {"$ref": "delayBetween"}` on `keyPress` (login-all, recharger, tyrs-after-ban*, zaken-from-da-main).
- [ ] `mouseClick`, `focusProcessWindow` and `getProcessInfo` are in the schema but have no handler: the config validates, then the shortcut fails with "No handler found". Add handlers or remove them from the schema.
- [ ] `mouseMoveLeftClick` calls `mouse.mouseMoveHuman` (move only, the same as `mouseMove`), not `mouse.moveLeftClick` (`/mouse/move-left-click`). The existing test asserts the current call. Not used in your configs.
- [ ] `loop: 0` runs forever (until paused) instead of 0 times: only `> 0` counts, everything else is treated as infinite.

## Remote commands
- [ ] `keyPress`: `key` as an array (several keys); `holdKeys` as a single key (only an array is tested); `durationDeviation` randomizes `duration`, and is ignored without `duration`; `key` from `$ref`
- [ ] `launchExe`: `assignVariable` stores the returned pid; `waitTimeout` sets the request timeout (`waitTimeout + 1000`); `waitTillFinish` is passed through
- [ ] `setWindowBounds`: `bounds` as a single `$ref` to an object
- [ ] any remote command: `delayBefore` / `delayAfter` from `$ref` (see bug above)
- [x] tested already: `typeText`, `setKeyboardLayout`, `mouseMove`, `leftMouseClick`, `killExeByName`, `killExeByPid`, `focusWindow`

## Get commands
- [ ] array `assignVariable` when the result is not an array -> "response is not an array"; and when the lengths differ (generic check in `GetLocalHandler`, only the `getWindowsIdByMultiplePids` check is tested)
- [ ] `destination` from `$ref`
- [x] tested already: `ping`, `getActiveWindow`, `getMonitors`, `getMonitorInfo`, `getWindow`, `getWindowsIdByPid`, `getPidsByName`, `getWindowsIdByMultiplePids`

## Local commands
- [ ] `print`: no test at all. Logs the evaluated expression, uses local and global variables, a broken expression fails the combination
- [ ] `expression`:
  - `assignVariable` with a dotted path (`a.b`) updates a nested field of a global variable
  - config load rejects both or neither of `assignVariable` / `assignLocalVariable`
- [ ] `prompt`:
  - whole question as a `$ref`
  - `$ref`s inside the question are resolved
  - the answer is saved as a global variable
  - a cancelled prompt aborts the combination
- [ ] `promptConfig`: empty message uses "Select config file"; empty `configPath` -> "No configs to select from"
- [ ] `reloadConfig` / `reloadVariables` with `""` reload the current file (test with the real `ConfigPath`, not the stub)
- [ ] `macro`: `delayBefore` / `delayAfter` on the macro call wait once before/after the whole macro; unknown macro name -> "Macro X not found"
- [ ] `transaction`: `delayBefore` / `delayAfter` on the transaction itself wait once before/after it
- [ ] `try` without `catch`: the error is swallowed and the combination continues
- [ ] `threads`: config load rejects a thread `name` longer than 10 characters
- [x] tested already: `if`, `loop` (count / -1 / condition), `shuffle` (random / reverse), `threads`, `transaction`, `try` / `catch` / `finally`, `assignLocalVariable` scope, `promptConfig` / `reloadConfig` / `reloadVariables` basics

## Config level
- [ ] `shortCut` format: rejected without a modifier, with more than 3 modifiers, with an unknown key; duplicate shortcuts rejected (case-insensitive)
- [ ] `clientPort` is used for `ips` entries without a port
- [ ] config `variables` section overrides the same top-level keys from `variables.jsonc`
- [ ] the `variables` description says "numeric strings auto-convert to integers": test it, or remove the claim
- [ ] `rgb.keyMapFn` maps shortcut keys to OpenRGB key names
- [x] tested already: `behaviour` (stacking / pausable / restart / `groupWith`), delays precedence, `ips` with port, macro variable schemas
