[![License](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/akoidan/hotkey-hub/blob/main/LICENSE) [![Coverage](https://coveralls.io/repos/github/akoidan/hotkey-hub/badge.svg?branch=main)](https://coveralls.io/github/akoidan/hotkey-hub?branch=main) [![Build Status](https://github.com/akoidan/hotkey-hub/actions/workflows/release.yaml/badge.svg)](https://github.com/akoidan/hotkey-hub/actions/workflows/release.yaml)

# Hotkey Hub

Press a hotkey on your PC and things happen on your other PCs: key presses, mouse clicks, text, starting programs, moving windows, sending files. What a hotkey does is written in a small [Lua](https://www.lua.org/) script.

## Quick start

1. On every PC that you want to control, start [http-remote-pc-control](https://github.com/akoidan/http-remote-pc-control). Its window title shows the ID of that PC, like `[K7QM-2XRD]`.
2. On your own PC, [install hotkey-hub](#install) and start it in a terminal. At the first start it asks which PC to control, which keys to press and what they should do, and writes `config.lua` into its [folder](#files). You can also write it yourself:
   ```lua
   config{
     ips = {
       laptop = "192.168.1.20", -- address: for PCs in the same network
       office = "K7QM-2XRD",    -- ID: works from everywhere
     },
   }

   shortcut("Alt+1", "Say hello", function()
     typeText("laptop", "Hello world")
     keyPress("office", "f1")
   end)
   ```
3. hotkey-hub asks to pair with every new PC: select Accept there, and check that both PCs show the same codes.
4. Press Alt+1.

## Install

| System | How |
|---|---|
| Windows | Download [`hotkey-hub.exe`](https://github.com/akoidan/hotkey-hub/releases/latest/download/hotkey-hub.exe) and run it |
| Ubuntu | Download [`hotkey-hub.deb`](https://github.com/akoidan/hotkey-hub/releases/latest/download/hotkey-hub.deb), then `sudo apt install ./hotkey-hub.deb` |
| Arch Linux | `yay -S hotkey-hub` |
| Other Linux | Download [`hotkey-hub.elf`](https://github.com/akoidan/hotkey-hub/releases/latest/download/hotkey-hub.elf), then `chmod +x hotkey-hub.elf`. Needs X11 |
| macOS 11+ | `brew tap akoidan/hotkey-hub https://github.com/akoidan/hotkey-hub && brew trust akoidan/hotkey-hub && brew install hotkey-hub`. Or download [`hotkey-hub.macos`](https://github.com/akoidan/hotkey-hub/releases/latest/download/hotkey-hub.macos), then `chmod +x hotkey-hub.macos && xattr -d com.apple.quarantine hotkey-hub.macos`, because it isn't signed by Apple. |

The Linux packages have a service. It can't ask questions, so [pair](#pairing) in a terminal first. Start it as the user who is logged in to X:
```bash
systemctl --user enable --now hotkey-hub
journalctl --user -o cat -u hotkey-hub -f # logs
```

## Config

The config is a normal Lua 5.4 script with extra functions, e.g. `keyPress`, `focusWindow`, `launchExe`, `uploadFile`, `delay`, `threads` and `promptSelect`.

- **All functions:** [documentation](https://akoidan.github.io/hotkey-hub) of the latest version, or `CONFIG.md` in [releases](https://github.com/akoidan/hotkey-hub/releases) for an older one.
- **Changes work at once:** save the file, and hotkey-hub loads it again. If there is a mistake, it shows it and the old shortcuts stay. Commands outside of shortcuts run again too. `config{autoReload = false}` turns it off.
- **Autocompletion:** install the Lua language server in your editor and open the folder of the config. `hotkey-hub.d.lua` has to be there: it's created together with the first config and updated with the app. If you wrote the config yourself, take it from releases.
- **Variables:** they are lost on restart. `persistVariable("wids", wids)` saves one, and every config gets it back.
- **Several configs:** `promptConfig("Reload config")` in a shortcut shows a list, `reloadConfig("other.lua")` loads one directly.
- **Without shortcuts** the config runs once and exits. `config{}` isn't needed either, so this is a complete file:
  ```lua
  uploadFile("192.168.1.20", {srcPath = "D:/games/a.txt"}) -- run it with: hotkey-hub --config-file upload.lua
  ```

## Pairing

PCs in `ips` are paired when the config loads. You can also do it by hand:
```bash
hotkey-hub --pair 192.168.1.20   # or an ID: hotkey-hub --pair K7QM-2XRD
```

With an ID, the PCs find each other through the public servers of [iroh](https://github.com/n0-computer/iroh), also behind NAT. The data is always encrypted. It goes directly if that's possible, otherwise through their relay, which is slower.

### Without pairing
Or start both apps once and copy the public keys yourself. Create the folders if they don't exist:

| From | To |
|---|---|
| this PC: `hotkey-hub/<name of this PC>.pub` | other PC: `http-remote-pc-control/allowed/` |
| other PC: `http-remote-pc-control/<its ID>.pub` | this PC: `hotkey-hub/pcs/` |

## Files

They are in `%APPDATA%\hotkey-hub` on Windows and `~/.config/hotkey-hub` on Linux and macOS. `hotkey-hub --help` shows how to change that.

| File | |
|---|---|
| `config.lua` | your config |
| `hotkey-hub.d.lua` | functions and types for your editor. Don't change it |
| `variables.json` | saved variables |
| `private.key` | key of this PC. Keep it secret: whoever has it can control your PCs |
| `pcs/` | public keys of paired PCs. Delete a file to remove the PC |

## Help

- **The app doesn't start:** a PC in `ips` isn't reachable, or another program uses the same hotkey. The last line says which. On Windows press R to try again.
- **`isn't paired`:** one of the PCs has a new `private.key`. Load the config again, or use `--pair`.
- **Reading the logs:** the ID in front of a command is the same in the logs of both PCs.
  ```txt
  [20:40:28.045] 2=mr7-th=0-t=msi: POST:204 msi /keyboard/key-press {"keys":["3"],"holdKeys":[]} ==>> void
  ```
  `2=mr7` is one press of the hotkey with the key 2, `th=0` the first function of `threads`, `t=msi` a `transaction`. Then comes the request with its HTTP status and the response.

## Upgrade

- **From 4.1:** update both apps. The default port is now 5525 instead of 5000. Change `port` in every `config.json` of http-remote-pc-control, and addresses in `ips` that have `:5000`. Fingerprints are longer now, `9FTA-M4XC-7KQD`, so that they don't look like IDs. PCs stay paired.
- **From 4.0:** update both apps. Certificates, `--cert-dir`, `--api-server` and `--api-port` are gone. Pair again, then you can delete the `certs` folders.
- **From 3:** also rewrite `.jsonc` configs in Lua. Rename `variables.jsonc` to `variables.json` and remove the comments.

## Development
See [CONTRIBUTING.md](CONTRIBUTING.md).
