[![License](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/akoidan/hotkey-hub/blob/main/LICENSE) [![Coverage](https://coveralls.io/repos/github/akoidan/hotkey-hub/badge.svg?branch=main)](https://coveralls.io/github/akoidan/hotkey-hub?branch=main) [![Build Status](https://github.com/akoidan/hotkey-hub/actions/workflows/release.yaml/badge.svg)](https://github.com/akoidan/hotkey-hub/actions/workflows/release.yaml)

# Hotkey Hub

Hotkey Hub is a powerful remote PC control tool that lets you bind hotkeys on one computer to trigger actions on another computer over HTTP. For example, you can press `alt+1` on your PC to trigger an `F1` keystroke on a remote PC.

## Features

- **Keyboard Control**: Bind local hotkeys to remote keystrokes
- **Mouse Control**: Move cursor and trigger clicks remotely
- **Process Management**: Run or kill executable files
- **Window Management**: Control window focus, size, and position

## Project Structure

The project needs these configuration and security files to work:

### Required Files
- `%APPDATA%/hotkey-hub/config.lua`: Main configuration file, a [Lua](https://www.lua.org/) script that defines your hotkeys and actions. Check [github-pages](https://akoidan.github.io/hotkey-hub/) or `CONFIG.md` in releases for detailed documentation.
- `%APPDATA%/hotkey-hub/private.key`: Key of this PC, made at the first start. Whoever has it can control your PCs
- `%APPDATA%/hotkey-hub/pcs/`: Public keys of paired PCs, saved by pairing

where `APPDATA` is `$XDG_CONFIG_HOME` (or `~/.config` if it's not set) on linux and `C:\Users\<username>\AppData\Roaming` on Windows. The directory can be changed with `--config-dir`.

### Optional Files
- `%APPDATA%/hotkey-hub/variables.json`: Variables saved by `persistVariable`. Can be changed with `--variables-file`

## Get started

### Remote
Install [http-remote-pc-control](https://github.com/akoidan/http-remote-pc-control) on a remote PC which you want to control.

### Pair with the remote PC (Required)
The title of http-remote-pc-control shows the ID of that PC, like `[K7QM-2XRD]`. Put it, or the address of the PC, into `ips` of your config, and hotkey-hub pairs with that PC when the config loads. Or do it by hand:
```bash
hotkey-hub --pair K7QM-2XRD      # works from everywhere
hotkey-hub --pair 192.168.1.20   # the same network, works without internet
```
1. The remote PC asks whether to accept yours. Compare the code in the question with the one in the title of hotkey-hub, and select Accept.
   If `oneTimePassword` is turned on there, it shows 6 digits first, type them into hotkey-hub.
2. hotkey-hub shows a code too. Compare it with the one in the question of the remote PC.

#### Without pairing
You can also copy the public keys by hand, e.g. if `pairing` is turned off on the remote PC. Start both apps once, then copy:

| From | To |
|---|---|
| this PC: `%APPDATA%/hotkey-hub/<name of this PC>.pub` | remote PC: `%APPDATA%/http-remote-pc-control/allowed/` |
| remote PC: `%APPDATA%/http-remote-pc-control/<its ID>.pub` | this PC: `%APPDATA%/hotkey-hub/pcs/` |

Create the folders `allowed` and `pcs` if they don't exist. Never copy `private.key`.

To remove a PC delete its file in `%APPDATA%/hotkey-hub/pcs`. To take away the access of hotkey-hub, delete its file in `allowed` on the remote PC.

An ID uses [iroh](https://github.com/n0-computer/iroh): its public servers help the PCs to find each other, also behind NAT.
The connection is direct if that's possible. Otherwise encrypted data goes through their relay, which is slower.

### Define Main Configuration (Required)

Example of `%APPDATA%/hotkey-hub/config.lua`:
```lua
config{
  ips = {
    this = "127.0.0.1",    -- an address: HTTPS, for PCs in the same network
    office = "K7QM-2XRD",  -- an ID: iroh, works from everywhere
  },
}

-- Needs 1 to 3 modifiers (alt, ctrl, shift, win) and a key: "Alt+1", "Ctrl+Shift+2"
shortcut("Alt+1", "Type text", function()
  typeText("this", "Hello world") -- literally types this text, key by key
end)
```

The config is a normal Lua 5.4 script: use its `if`, loops, variables and functions. On top of that the app gives it:
- [Flow](https://akoidan.github.io/hotkey-hub/#flow): `delay`, `transaction`, `threads`, `shuffle`, `try`
- Remote commands: `keyPress`, `typeText`, `mouseMove`, `focusWindow`, `launchExe`...
- Info about the remote PC: `getActiveWindow`, `getPidsByName`, `getMonitors`...
- Prompts in the terminal: `promptSelect`, `promptText`...

#### Scripts without shortcuts
`config{}` and shortcuts are optional. This is a complete file, commands can use an address instead of a PC name:
```lua
uploadFile("192.168.1.2", {srcPath = "D:/games/a.txt"}) -- port 5000, or "192.168.1.2:5001"
```
`hotkey-hub --config-file upload.lua` runs it once and exits, with code 1 if it failed.
It can run while another hotkey-hub with shortcuts is open.

#### How to build config
- For the latest `main` branch documentation is available at [github-pages](https://akoidan.github.io/hotkey-hub)
- Documentation per specific version is available in [releases](https://github.com/akoidan/hotkey-hub/releases) at `CONFIG.md`
- For autocompletion and type checks install the Lua language server (VSCode, WebStorm, Neovim...) and put `hotkey-hub.d.lua` from releases next to your config

### Variables (Optional)
Variables are normal Lua variables. A variable without `local` is shared by all shortcuts, and is lost on restart.
To keep one, call `persistVariable("wids", wids)`: it's saved to `%APPDATA%/hotkey-hub/variables.json` (or `--variables-file`)
and is already set when any config starts.

### Switching configs
These functions can be used in a shortcut like any other:
- `promptConfig("Reload config")`: shows a list of previously loaded configs in the terminal and loads the selected one.
- `reloadConfig("other.lua")`: loads another config. Without a path reloads the current one.
- `reloadVariables("other.json")`: loads another variables file. Without a path reloads the current one.

### Upgrade from version 4.0
- Certificates aren't used any more, and `--cert-dir` is gone. Update both apps and run `hotkey-hub --pair` once for every PC. You can delete the `certs` folders.
- `--api-server`, `--api-port` and `/reload` are gone. To load another config use [promptConfig or reloadConfig](#switching-configs), or restart the app.

### Upgrade from version 3
Configs in `.jsonc` don't work any more, rewrite them in Lua. `variables.jsonc` isn't read any more: rename it to `variables.json` and remove the comments if you want to keep your variables.

### Install the app

#### Ubuntu
- Download `hotkey-hub.deb` from [releases](https://github.com/akoidan/hotkey-hub/releases).
- Install the package `sudo dpkg -i hotkey-hub.deb`
- [Pair](#pair-with-the-remote-pc-required) with your PCs
- Put configs in `~/.config/hotkey-hub/config.lua`
- Put variables in `~/.config/hotkey-hub/variables.json`
- Start the service as a normal user: `systemctl --user start hotkey-hub` should be the same user as logged in X
- To view logs check `journalctl --user -o cat -u hotkey-hub -f`

#### Archlinux
- Install the package with `yay` or `paru` from AUR `yay -S hotkey-hub`
- [Pair](#pair-with-the-remote-pc-required) with your PCs
- Put configs in `~/.config/hotkey-hub/config.lua`
- Put variables in `~/.config/hotkey-hub/variables.json`
- Start the service as a normal user: `systemctl --user start hotkey-hub` should be the same user as logged in X
- To view logs check `journalctl --user -o cat -u hotkey-hub -f`

#### Other Linux distro
- You need an X11 server
- Download `hotkey-hub.elf` from [releases](https://github.com/akoidan/hotkey-hub/releases).
- run `chmod +x hotkey-hub.elf`
- [Pair](#pair-with-the-remote-pc-required) with your PCs
- Put configs in `~/.config/hotkey-hub/config.lua`
- Put variables in `~/.config/hotkey-hub/variables.json`
- Start the service from the non-root X user `./hotkey-hub.elf`
- If you need systemd unit, check [hotkey-hub.service](./packages/hotkey-hub.service)

#### Windows
- Download `hotkey-hub.exe` from [releases](https://github.com/akoidan/hotkey-hub/releases).
- [Pair](#pair-with-the-remote-pc-required) with your PCs
- Put config file into `C:\Users\<username>\AppData\Roaming\hotkey-hub\config.lua`
- Run `hotkey-hub.exe`.

### Help
 - The app pings clients at startup to verify connections. If one/more clients in `ips` of the config section is not reachable, the app won't start: on Linux it exits with code 1, on Windows it waits for `R` (retry) or `Q` (exit).
 - `This PC isn't paired` or `This client isn't paired with this PC`: run `hotkey-hub --pair` again. Happens if one of the PCs has a new `private.key`.
 - If the shortcut already taken you the app won't start as well with a corresponding error.
 - You can check cli arguments with `hotkey-hub --help`

## Log example
The app generates detailed logs to help understand complex command sequences. 
Every log line has its own request id (same for hotkey-hub and http-remote-pc-control), which allow to track complex structures.
Let's review log line:
```txt
[20:40:28.045] 2=mr7-th=0-t=msi: POST:204 msi /keyboard/key-press {"keys":["3"],"holdKeys":[]} ==>> void
```
- `[20:40:28.045]` - time and milliseconds
- `2=mr7` - alt+2 or similar keypress where 2 is the key, and `mr7` is the id of this keypress
- `th=0` - first function of `threads`
- `t=msi` - inside of `transaction("msi", ...)`
- `POST:204 msi` - a post request to `msi` (a name from `ips`) is finished with HTTP status 204
- `/keyboard/key-press` - url of the request, then its json payload
- `==>> void` - response, which is empty here

## Development documentation
Check [CONTRIBUTING.md](CONTRIBUTING.md)
