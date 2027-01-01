# 1. Trust saved public keys instead of a CA, connect over HTTPS or iroh

- **Status:** accepted
- **Date:** 2027-01-01
- **Applies to:** hotkey-hub and http-remote-pc-control

## Problem

To add a PC today, the user generates a CA and certificates, copies them by hand and writes the IP into the config.
That is too hard for people who don't program, and it doesn't work when the PCs are in different networks behind NAT.

## Decision

1. **No CA anymore.** Every PC makes its own permanent key pair at the first start.
   Both sides keep a list of public keys they trust, and compare the key of the connection with it.
2. **Two ways to connect**, with the same keys, the same endpoints and the same Lua commands: HTTPS and [iroh](https://github.com/n0-computer/iroh).
3. **PCs are paired with an ID and an Accept question**, which swaps the public keys. Nobody copies files.
   A one-time password can be turned on in addition.
4. **hotkey-hub loses its API server.**

### First start

| | http-remote-pc-control | hotkey-hub |
|---|---|---|
| `private.key` is missing | makes the permanent key pair, used for the endpoints | the same |
| `id` in `config.json` is missing | makes a random ID of 8 characters (40 bits) and saves it there | has no ID, because nobody connects to it |
| Prints at every start | its ID | the fingerprint of its public key |
| Window title | `[K7QM-2XRD] http-remote-pc-control`, the text can be changed with `title` | `[9FTA-M4XC-7KQD] config name` |

- **ID:** the **ID key** pair, used for finding the PC, is calculated from it (Argon2, then Ed25519), so only the ID is saved.
- **Fingerprint:** the first 12 characters (60 bits) of the hash of the public key. It's always calculated, never saved.
- An existing `private.key` is never overwritten. If it can't be read, the app stops with an error: a new key would silently break all pairings.
- **New private key:** delete `private.key` and restart. The PC then has to be paired again with all others, because they only know the old key.
  If the old key was stolen, its `.pub` file also has to be deleted on the other PCs. Until then the thief can still use it.
- In an existing `config.json` only a missing `id` is added, the other settings stay as they are.

### Settings of http-remote-pc-control

`config.json` is created at the first start with a random ID and these defaults:

```json
{
  "id": "K7QM-2XRD",
  "title": "http-remote-pc-control",
  "port": 5525,
  "logLevel": "log",
  "iroh": true,
  "pairing": true,
  "oneTimePassword": false,
  "autoAccept": false
}
```

To get a new ID, delete the `id` line and restart. PCs that are already paired keep working.
Don't copy the line to another PC: both would have the same ID.

`title` is shown in the title of the window after the ID, e.g. `[K7QM-2XRD] Living room`.

`port` is used for both HTTPS (TCP) and iroh (UDP). `logLevel` is `fatal`, `error`, `warn`, `log`, `debug` or `verbose`.

| Setting | If it's `false` |
|---|---|
| `iroh` | only HTTPS: no UDP port, no connection to iroh's servers. Pairing works with the address instead of the ID |
| `pairing` | `/connect` refuses everything and the ID key isn't online. PCs that are already paired keep working |
| `oneTimePassword` | the ID and Accept are enough for pairing |
| `autoAccept` | the Accept question always comes. If it's `true`, the right one-time password is enough |

An unknown setting is an error, so that a typo doesn't go unnoticed.
`autoAccept` without `oneTimePassword` is an error too: everybody who knows the ID could control the PC.

### Command line arguments

| App | Argument | |
|---|---|---|
| both | `--config-dir` | folder with `private.key` and the other files from "Saved files". Replaces `--cert-dir` |
| both | `--log-level` | wins over the log level from the config |
| hotkey-hub | `--config-file`, `--variables-file` | as before |
| hotkey-hub | `--pair <ID or address>` | pairs with a PC and exits |

hotkey-hub has no `config.json`, its log level is in `config.lua`: `config{logLevel = "debug"}`.
Messages before the config is loaded use `--log-level`, or `log` without it.

### Two ways to connect

| | HTTPS | iroh |
|---|---|---|
| Needs | the address and the public key | only the public key |
| Works | in the local network, or with an open port | everywhere, also behind NAT |
| Port | TCP 5525 | UDP 5525 |
| Extra servers | none | iroh's lookup and relay |
| Clients | hotkey-hub, curl, Postman, scripts | only programs with iroh |

**HTTPS without iroh is a normal HTTPS server.** The client attaches its own key and a self-signed certificate, e.g. in Postman's
client certificate settings. The certificate is only a wrapper for the public key: who signed it, its name and its dates are ignored.
TLS proves that the client owns the key. Any type of key works, hotkey-hub has Ed25519.

**The server has two certificates,** because Windows can't use Ed25519 ones. hotkey-hub offers the protocol `hotkey-hub` in the TLS handshake (ALPN)
and gets the one with the permanent key. All others get an ordinary self-signed one (ECDSA P-256), saved as `https.crt`, which they can trust or ignore.

In Lua a PC is a name from `ips`, an ID or an address. An ID means iroh, an address means HTTPS:

```lua
config{
  ips = {
    lenovo = "192.168.1.20:5525", -- HTTPS
    office = "K7QM-2XRD",         -- iroh
  },
}
keyPress("office", "a")
keyPress("K7QM-2XRD", "a")        -- the same PC, works without config{}
```

- **An ID** is only used to find the saved public key, `pcs/K7QM-2XRD.pub`. hotkey-hub connects with that key and never with the ID key,
  because everybody who knows the ID can calculate the ID key. Without the file it's an error: `K7QM-2XRD isn't paired`.
- **Unknown PCs in `ips`**, by ID or address, are paired while `config{}` runs, one after another: before the first command and before the shortcuts are registered.
  If one fails, the config isn't loaded. Without a terminal it's an error right away. A PC that doesn't answer isn't paired, it gets the usual error.
- **An address:** the PC must have any of the keys in `pcs`.

### Who is allowed

- `/connect` is open to everyone, but needs an Accept, a one-time password, or both.
- All other endpoints answer `401` if the client's public key isn't in the `allowed` folder. The check is on the whole router, not on each endpoint.
- The key always comes from the connection (TLS or iroh), never from the body: public keys aren't secret, so anybody could send one.

### Pairing

**Default: ID and Accept**

1. http-remote-pc-control shows its ID in the title, and is online on iroh under its ID key.
2. The user puts the ID into `ips` or types it after `--pair`. hotkey-hub calculates the same ID key and connects to it.
   In the local network the address works instead of the ID, over HTTPS and without iroh.
3. http-remote-pc-control asks in its terminal. Decline is selected at first, so that pressing Enter by mistake is harmless:

   ```
   main-pc [9FTA-M4XC-7KQD] wants to control this PC [P2XW-7HJD-5VNE]
     Accept
   > Decline
     Decline and turn pairing off
   ```

   The user compares `9FTA-M4XC-7KQD` with the title of hotkey-hub. No answer in a minute means Decline.
4. After Accept, http-remote-pc-control sends its permanent public key. hotkey-hub shows its fingerprint and asks whether it's `P2XW-7HJD-5VNE`.
   Yes is the default, but No if that PC had another key before.
5. Both save each other's public key. hotkey-hub uses the ID of the other PC as the file name, also if it was paired by its address.

**With `oneTimePassword`**

- The first answer of `/connect` says whether a password is needed: `{"oneTimePassword": true}`. hotkey-hub asks for the digits only then.
  A fake PC could say `false`, but then the user has to confirm the fingerprint in step 4, like without a password.
- When hotkey-hub connects, http-remote-pc-control shows 6 digits, which the user types into hotkey-hub. The Accept question comes only after the right digits,
  or not at all with `autoAccept`.
- The digits are random, new for each attempt, and only work for that connection. They are gone after the pairing, after 3 wrong tries, or after 2 minutes.
- They are never sent. Both sides check that the other one knows them (SPAKE2), and the check covers both permanent keys. That's why step 4 isn't needed.
- After 10 wrong tries in total, over all attempts, pairing is off until the next start. So the chance to guess the digits is about 0.001%, also with `autoAccept`.
- Without a terminal, e.g. as a Linux service, the digits are written to the log. Nobody can answer the Accept question there,
  so a service needs both `oneTimePassword` and `autoAccept`.

**What an attacker who knows the ID can do**

| | Default | With `oneTimePassword` |
|---|---|---|
| Make the Accept question appear | yes, one at a time, until the user turns pairing off | no |
| Pretend to be this PC, because the ID key can be calculated from the ID | noticed only if the user compares the fingerprint in step 4 | fails |
| Block pairing | yes | yes |
| Use any other endpoint, or disturb PCs that are already paired | no | no |

The ID key can only be used for `/connect`. Over iroh the permanent public key is only given to somebody who was accepted, over HTTPS everybody can see it.
New attempts are limited to one per second, and another PC has to wait until the current one is over.

For programs other than hotkey-hub, e.g. Postman, put a file with the client's public key into the `allowed` folder.

### The Accept question in the terminal

It must not break two fixes that http-remote-pc-control already has: a paused console doesn't block requests, and focusing windows works from the background.

- **Own thread:** the question waits for keys on its own thread, never on the main or the native one. Requests keep working while it's open.
- **The one-minute limit is outside of that thread.** A paused console can block the thread itself. An answer after the limit is ignored.
- **QuickEdit stays off**, and the mouse isn't used.
- **Old key presses are thrown away before the question appears.** Otherwise "Up, Enter" typed earlier in the terminal would be taken as Accept.
- **It never takes the focus.** That would take it from a game, and key presses from PCs that are already paired would answer the question.
- **Logs wait until the question is closed**, so they don't draw over it. The log queue keeps the last 5000 lines.

### Logs

At the normal level, one line for each thing the user may want to know. Single steps and addresses that were tried are `debug`.

http-remote-pc-control:
```
Listening port 5525
To control this PC run hotkey-hub --pair K7QM-2XRD, its fingerprint is P2XW-7HJD-5VNE
main-pc [9FTA-M4XC-7KQD] wants to pair. The fingerprint of this PC is P2XW-7HJD-5VNE
main-pc [9FTA-M4XC-7KQD] is paired and can control this PC. The fingerprint of this PC is P2XW-7HJD-5VNE
main-pc connected directly from 192.168.1.5 (iroh)
main-pc disconnected (iroh)
Wrong one-time password, 2 of 10 tries
Pairing is turned off after 10 wrong tries. Restart the app to turn it on
Refused unknown PC [T3KD-88WA-9RBC] from 192.168.1.77, 14 requests since the last message
iroh's servers don't answer. PCs can only connect by address
```

hotkey-hub:
```
The fingerprint of this PC is 9FTA-M4XC-7KQD
Connected to K7QM-2XRD through the relay (iroh, 45 ms)
Connected to K7QM-2XRD directly at 192.168.1.30 (iroh, 1 ms)
Lost the connection to K7QM-2XRD (iroh), trying again
K7QM-2XRD isn't paired, run: hotkey-hub --pair K7QM-2XRD
iroh's servers don't answer. PCs can only be reached by address
```

- A line appears when something changes, not for each request. Unknown PCs are summed up once a minute, so that nobody can flood the log.
- Private keys are never logged. One-time passwords are, they are useless after the pairing.
- HTTPS makes a new connection for every request, so only iroh connections have lines about them.

### How a connection is established

```mermaid
sequenceDiagram
    actor User
    participant Hub as hotkey-hub
    participant Iroh as iroh lookup and relay
    participant PC as controlled PC

    Note over Hub,PC: Pairing, only once
    PC->>Iroh: ID key is online
    PC-->>User: Show the ID
    User->>Hub: Put the ID into the config, or use --pair
    Hub->>Hub: Calculate the ID key from the ID
    Hub->>Iroh: Where is the ID key?
    Iroh-->>Hub: Reachable through this relay
    Hub->>PC: Connect with its own permanent key, POST /connect
    PC-->>Hub: Is a one-time password needed?
    opt oneTimePassword is on
        PC-->>User: Show 6 new digits
        User->>Hub: Type the 6 digits
        Hub->>PC: Check that both know them, 401 if not
    end
    opt autoAccept is off
        PC->>User: main-pc [9FTA-M4XC-7KQD], Accept or Decline?
        User-->>PC: Answer
    end
    alt Accept, or the right password with autoAccept
        PC->>PC: Save allowed/main-pc.pub
        PC-->>Hub: Permanent public key of the PC
        opt oneTimePassword is off
            Hub->>User: Is it P2XW-7HJD-5VNE?
            User-->>Hub: Yes
        end
        Hub->>Hub: Save pcs/K7QM-2XRD.pub
    else Decline, or no answer in a minute
        PC-->>Hub: 403
    end

    Note over Hub,PC: Every later connection, it stays open for many requests
    alt Address
        Hub->>PC: HTTPS to the address, both prove their keys
    else ID
        Hub->>Hub: Read the permanent public key from pcs/K7QM-2XRD.pub
        Hub->>Iroh: Where is the PC's permanent public key?
        Iroh-->>Hub: Reachable through this relay
        Hub->>PC: iroh through the relay, both prove their keys
        Hub->>PC: Try a direct connection, stay on the relay if it fails
    end
    Hub->>Hub: Stop if it isn't a public key from pcs
    Hub->>PC: POST /keyboard/key-press
    alt Public key is in the allowed folder
        PC-->>Hub: 204, the key is pressed
    else Unknown public key
        PC-->>Hub: 401
    end
```

### Saved files

In `%APPDATA%\http-remote-pc-control` and `%APPDATA%\hotkey-hub`, on Linux in `~/.config`:

```
http-remote-pc-control/          hotkey-hub/
  private.key   secret             private.key   secret
  config.json   ID and settings    pcs/
  allowed/                           K7QM-2XRD.pub
    main-pc.pub                      T4WN-8HCP.pub
    laptop.pub
  https.key     secret, for programs other than hotkey-hub
  https.crt
  K7QM-2XRD.pub own public key     main-pc.pub   own public key
```

- One file per PC, with its public key. In `allowed` the file name is the name of the PC, in `pcs` it's the ID.
- **Without pairing:** each app saves its own public key with the name that the other side needs. Copy `main-pc.pub` to `allowed` and `K7QM-2XRD.pub` to `pcs`.
- Remove a PC: delete its file. Works without a restart.
- A PC with a new ID is still found by the old one, because the file and the key stay the same.
- The names and IDs come from the other PC, so only letters, digits, `-` and `_` are allowed. Otherwise it could write outside of the folder.
- If the file already exists with another key, e.g. because that PC has a new `private.key`, the app asks whether to replace it.
  With `autoAccept` nobody is asked, and it's replaced.

### What is removed

- **http-remote-pc-control:** `--generate`, `--if-missing` and `--create-client-tls`, because a normal start makes the key and pairing does the rest.
  The systemd unit has to drop its `--generate` line. `--port` moves to `config.json`. `ca-cert.pem` isn't read anymore.
- **hotkey-hub:** `ca-cert.pem` isn't read anymore, it compares the server's public key with the files in `pcs`.
- **hotkey-hub's API server:** `--api-server`, `--api-port` and `POST /reload`.
  The config is changed with `promptConfig` or a restart. The systemd unit has to drop `--api-server`.

## Consequences

- Users need no certificates, IPs or open ports.
- **Breaking:** existing PCs have to be paired again, and clients with a certificate from the old CA aren't accepted. Needs a new major version.
- One PC can be removed without touching the others, and there is no CA key that could be stolen.
- Strangers can reach `/connect`. Today TLS already refuses them. A test has to check that every other endpoint answers `401` to an unknown key.
- `hotkey-hub --config-file upload.lua` always runs as its own process, next to the one with the shortcuts.
- PCs behind NAT depend on iroh's lookup and relay servers. The public ones are for development and testing,
  so before real users we have to host our own or pay for it. The relay can't read the traffic.
- By default the security of pairing depends on the user: they have to compare the fingerprints and not accept strangers.
- Nobody hands out the IDs, so two PCs can get the same one: 0.005% with 10,000 PCs, about 37% with 1 million.
  The fingerprints then don't match, and a new ID fixes it. PCs that are already paired aren't affected.
- The controlled PC is always online under two keys: the ID key for pairing and the permanent key for everything else.
- Whoever copies hotkey-hub's `private.key` can control all its PCs.
- A PC that loses its `private.key` has to be paired again.

## Measured

Two PCs in the same network, iroh 1.7 with its public servers, the PC found by an ID of 8 characters, 600 small requests each:

| | iroh | HTTPS |
|---|---|---|
| Median | 0.94 ms | 0.93 ms |
| 99% are faster than | 1.37 ms | 1.51 ms |

- hotkey-hub needs 3.4 s at the start until iroh is ready, and about 0.5 s until the connection is direct.
- Before that, a request goes through the relay and takes about 220 ms. So hotkey-hub connects at the start and not at the first key press.
- Uploading 100 MB to the same PC takes 0.47 s over iroh and 0.15 s over HTTPS (release build, without a network in between).

## Rejected

- **Public keys in `variables.json`:** the app rewrites this file all the time, and `--variables-file` can switch to another one,
  which would lose all pairings.
- **Public keys in `config.lua`:** every config would need a copy of all keys, and the app would have to edit the user's code.
- **Keeping the CA next to the lists:** two ways to be trusted are harder to understand and to check.
- **Cloudflare Worker + STUN + our own QUIC connection:** free to host, but we would write and test the NAT part ourselves.
- **WebRTC:** has its own keys and encryption, and also needs a server to get started.
- **9-digit ID, like RustDesk:** short enough to guess, so it needs our own server to turn IDs into public keys.
- **Digits that change every 30 seconds:** only useful if they are visible all the time. Ours appear when somebody pairs, and disappear after it.
- **The one-time password always on:** safer, but one more thing to type for every user.
- **One temporary code without an ID:** less to type, but there is nothing permanent to recognize a PC by.

## Open questions

- Does the direct connection also work between two different networks, and how fast are uploads there? Only one network was tested.
- iroh's local discovery should find PCs in the same network without internet. Has to be tested, also together with the Windows firewall.
- How does the user notice the Accept question if the terminal is covered? A sound or a blinking taskbar button, without taking the focus.
- How would a UI talk to a running hotkey-hub without the API server?
- Who hosts the relay and the lookup server, and who pays for it?
