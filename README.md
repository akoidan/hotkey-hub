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
- `%APPDATA%/hotkey-hub/certs/cert.pem`: Client certificate for mutual TLS authentication
- `%APPDATA%/hotkey-hub/certs/key.pem`: Client private key
- `%APPDATA%/hotkey-hub/certs/ca-cert.pem`: CA certificate

where `APPDATA` is `$XDG_CONFIG_HOME` (or `~/.config` if it's not set) on linux and `C:\Users\<username>\AppData\Roaming` on Windows.

### Optional Files
- `%APPDATA%/hotkey-hub/variables.json`: Variables saved by `persistVariable`. Can be changed with `--variables-file`

## Get started

### Remote
Install [http-remote-pc-control](https://github.com/akoidan/http-remote-pc-control) on a remote PC which you want to control.

### Certificates (Required)
The client and server use [mutual TLS authentication](https://www.cloudflare.com/learning/access-management/what-is-mutual-tls/).
Generates them based on [Certificates](https://github.com/akoidan/http-remote-pc-control?tab=readme-ov-file#certificates) section.
You need to have following files which you can copy from `%APPDATA%/http-remote-pc-control/certs/client/` when generating with `http-remote-pc-control`:
- `%APPDATA%/hotkey-hub/certs/key.pem`
- `%APPDATA%/hotkey-hub/certs/cert.pem`
- `%APPDATA%/hotkey-hub/certs/ca-cert.pem`

where `APPDATA` is `$XDG_CONFIG_HOME` (or `~/.config` if it's not set) on linux and `C:\Users\<username>\AppData\Roaming` on Windows. The directory can be changed with `--cert-dir`.

**If client and server certificates are different, you'll get an exception on startup indicating that the server is unable to connect to the client**

Server and client print log: 
```txt
CA cert loaded from /home/andrew/.config/hotkey-hub/certs/ca-cert.pem endswith NDTS
```
the ending identifier should be same on both.

### Define Main Configuration (Required)

Example of `%APPDATA%/hotkey-hub/config.lua`:
```lua
config{
  ips = {
    this = "127.0.0.1", -- replace with the IP of the remote PC where http-remote-pc-control is installed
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
If hotkey-hub with `--api-server` is already running, it runs the script and keeps its own shortcuts.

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

### Upgrade from version 3
Configs in `.jsonc` don't work any more. Convert them, it needs a copy of this repo and Node.js:
```bash
npm install --no-save --no-package-lock acorn jsonc-parser
node scripts/jsonc-to-lua.js config.jsonc output-folder
```
It prints what it couldn't translate. `variables.jsonc` isn't read any more: rename it to `variables.json` and remove the comments if you want to keep your variables.

### Install the app

#### Ubuntu
- Download `hotkey-hub.deb` from [releases](https://github.com/akoidan/hotkey-hub/releases).
- Install the package `sudo dpkg -i hotkey-hub.deb`
- Put certificates in `~/.config/hotkey-hub/certs`
- Put configs in `~/.config/hotkey-hub/config.lua`
- Put variables in `~/.config/hotkey-hub/variables.json`
- Start the service as a normal user: `systemctl --user start hotkey-hub` should be the same user as logged in X
- To view logs check `journalctl --user -o cat -u hotkey-hub -f`

#### Archlinux
- Install the package with `yay` or `paru` from AUR `yay -S hotkey-hub`
- Put certificates in `~/.config/hotkey-hub/certs`
- Put configs in `~/.config/hotkey-hub/config.lua`
- Put variables in `~/.config/hotkey-hub/variables.json`
- Start the service as a normal user: `systemctl --user start hotkey-hub` should be the same user as logged in X
- To view logs check `journalctl --user -o cat -u hotkey-hub -f`

#### Other Linux distro
- You need an X11 server
- Download `hotkey-hub.elf` from [releases](https://github.com/akoidan/hotkey-hub/releases).
- run `chmod +x hotkey-hub.elf`
- Put certificates in `~/.config/hotkey-hub/certs/`
- Put configs in `~/.config/hotkey-hub/config.lua`
- Put variables in `~/.config/hotkey-hub/variables.json`
- Start the service from the non-root X user `./hotkey-hub.elf`
- If you need systemd unit, check [hotkey-hub.service](./packages/hotkey-hub.service)

#### Windows
- Download `hotkey-hub.exe` from [releases](https://github.com/akoidan/hotkey-hub/releases).
- Put certificates into `C:\Users\<username>\AppData\Roaming\hotkey-hub\certs`
- Put config file into `C:\Users\<username>\AppData\Roaming\hotkey-hub\config.lua`
- Run `hotkey-hub.exe`.

### Apply new config
If server is started under linux using systemd or with flag `--api-server`, running `hotkey-hub` with `--config-file` or `--variables-file` parameter will apply new configuration to existing server via http api, instead of creating a new process. E.g. after initial start of `systemctl --user start hotkey-hub`, use:
```bash
hotkey-hub --config-file=~/my-config.lua 
```

### Help
 - The app pings clients at startup to verify connections. If one/more clients in `ips` of the config section is not reachable, the app won't start: on Linux it exits with code 1, on Windows it waits for `R` (retry) or `Q` (exit).
 - If the certificats are incorrect you will get connection errors in the output and app will exit, e.g. unable to ping the client.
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
