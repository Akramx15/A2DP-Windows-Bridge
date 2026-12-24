---
title: Debug peer (developer note)
layout: default
nav_exclude: true
english_only: true
---

# Debug peer (developer note)

The debug peer lets you test keyboard, mouse and file sharing without a real
device. It acts as a keyboard, a mouse and a file transfer partner, and you
control it with commands.

- You can script a test. Nobody has to press keys or pair a device by hand.
- The peer logs every message sent or received, with a timestamp.
- The same commands work on a virtual link and on a real Bluetooth adapter.
- The peer can run on a second PC and accept commands over the network.

{: .warning }
Only the virtual link has been tested. The peer has not run on a real adapter
or a second PC yet.

## Quick start

Set up the Python environment once with `python tools/emu/setup_env.py`. Then
start the peer from that environment:

```
tools/emu/.venv/Scripts/python.exe tools/emu/debug_peer.py
```

The peer prints `READY` and waits. Run a scenario in a second terminal. The
scenario waits up to 30 seconds for BlueCaster:

```
python tools/emu/peer_scenario.py tools/emu/peer/scenarios/typing.json
```

Start BlueCaster in a third terminal:

```
bluecaster-core --cli --hci-tcp 127.0.0.1:9001 --hid-test 20 --hid-device 00:A2:D0:00:00:20
```

You can also send a single command:

```
python tools/emu/peer_scenario.py --command '{"cmd": "state"}'
```

On the virtual link, the peer never types on your PC. With `--hci-tcp`,
BlueCaster only decodes and counts the input, even if keyboards and mice are
turned on in the settings.

### `debug_peer.py` options

| Option | Meaning |
| --- | --- |
| `--transport SPEC` | `virtual` (default), or a Bumble transport such as `usb:0` |
| `--port` | Port for BlueCaster on the virtual link (default 9001) |
| `--address` | Bluetooth address of the peer on the virtual link (default `00:A2:D0:00:00:20`) |
| `--control-port` | Port for commands (default 9021, `0` picks a free port) |
| `--listen` | Address for commands (default `127.0.0.1`). Any other address needs a token. |
| `--token` | The token clients must send. The variable `BLUECASTER_PEER_TOKEN` does the same. |
| `--files DIR` | The only folder the peer reads files from and saves files to (default `tools/emu/out/debug-peer`) |
| `--keys FILE` | Keeps the pairing keys in a file, so the peer stays paired after a restart |
| `--capture FILE` | Records the peer's Bluetooth traffic |

## Commands

Send one JSON object per line over TCP. Every request gets one reply with the
same `id`. Events can arrive at any time between replies.

```
-> {"id": 1, "cmd": "type", "text": "Hi"}
<- {"id": 1, "ok": true, "result": {"role": "hid", "reports": ["01 02 00 0b 00 00 00 00 00", ...]}}
<- {"event": "disconnected", "seq": 9, "time": 1798076170.01, "address": "...", "transport": "classic", "reason": "0x13"}
```

A command that fails returns `"ok": false` and an `error` message. The peer runs
input commands one at a time. Other commands can run in parallel, so you can
send `drop` while the peer is typing a long text.

| Command | Arguments | What it does |
| --- | --- | --- |
| `start_role` | `role` | Starts a keyboard and mouse: `hid` (classic) or `hogp` (LE) |
| `stop_role` | `role` | Stops that role |
| `connect` | `address`, `encrypt`, `connect_timeout` | Connects the classic keyboard and mouse to a PC. An LE keyboard waits for the PC instead. |
| `disconnect` | `address`, `transport` | Closes the channels, then the link |
| `drop` | `address`, `transport`, `stay_away` | Ends the link immediately, even with keys held. With `stay_away`, the peer cannot be reached until the next `start_role`. |
| `type` | `text` or `keys`, `gap` | Presses and releases each key |
| `key_down`, `key_up` | `key` | Holds or releases a key. `key_up` without a key releases all of them. |
| `mouse_move` | `dx`, `dy`, `steps`, `gap` | Moves the pointer |
| `mouse_button` | `button`, `action` | `left`, `right`, `middle`, `back` or `forward`; `click`, `down` or `up` |
| `mouse_wheel` | `delta` | Turns the wheel. Positive values scroll up. |
| `consumer` | `key`, `action` | `volume_up`, `volume_down`, `mute` or `play_pause` |
| `report` | `hex` | Sends any input report, starting with the report ID |
| `serve` | `dir`, `max_size`, `max_packet` | Starts receiving files |
| `stop_serve` | | Stops receiving files |
| `push` | `address`, `name`, `type`, and one of `path`, `text`, `base64`, `size`; `abort_after` | Sends a file. `size` sends generated data of that many bytes. `abort_after` cancels the transfer after that many bytes. |
| `files` | | Lists the received files with size and SHA-256 |
| `state` | | Shows the roles, the links and the keys held |
| `log` | `since`, `dir`, `kind`, `limit` | Returns everything the peer sent, received and noticed |
| `received` | `since` | Returns only what the peer received |
| `help` | | Lists every command with its arguments |
| `quit` | | Shuts down the peer |

Notes on the arguments:

- Input commands also accept `role`, required only when both roles are ready.
- A key is a character, a name such as `enter` or `f5`, a combination such as
  `ctrl+shift+a`, or a usage number such as `0x04`.
- The peer types like a US keyboard. If Windows uses another layout, some
  characters come out differently.
- Every input command returns the exact reports sent, so a test can compare
  them with what BlueCaster passed on.
- The other file options are `max_packet`, `encrypt`, `channel` and
  `connect_timeout`.

### Events

| Event | When |
| --- | --- |
| `connected`, `disconnected` | A link starts or ends |
| `encrypted`, `paired`, `pairing_failed` | The security of a link changes |
| `ready` | The PC can receive input from this role |
| `output_report` | The PC sent a report, such as the keyboard lights |
| `file_received` | A file arrived completely |
| `file_refused`, `file_aborted`, `obex_error` | A file did not arrive, with the reason |
| `file_sent`, `file_not_sent` | A `push` ended |

{: .note }
When the peer opens the connection, BlueCaster reads the peer's description
after `ready`. Wait two seconds before sending input, or the input is lost.

### Received files

- The peer keeps only the last part of a file name and replaces characters
  that Windows does not allow.
- The peer never overwrites an existing file. The new file is named `name (1)`.
- The peer deletes incomplete files.
- The peer refuses files over `max_size` (64 MB by default).

## Scenarios

A scenario is a JSON file with a list of steps. The scenario stops at the first
step that fails. `tools/emu/peer/scenarios/` has four examples.

```json
{
  "description": "Types a line and checks the keyboard lights",
  "steps": [
    {"do": "start_role", "role": "hid"},
    {"do": "connect", "connect_timeout": 30},
    {"wait": "ready", "timeout": 10},
    {"sleep": 2},
    {"do": "type", "text": "hello\n", "save": "typed"},
    {"do": "key_down", "key": "capslock", "expect": {"reports": ["01 00 00 39 00 00 00 00 00"]}},
    {"do": "key_up"},
    {"wait": "output_report", "match": {"lights": ["caps_lock"]}, "timeout": 5}
  ]
}
```

In this example, the last step needs a PC that really receives the input. On
the virtual link, Caps Lock never changes.

| Step | What it does |
| --- | --- |
| `do` | Runs a command. `expect` lists what the result must contain. `expect_error` is part of the error the command must return. |
| `wait` | Waits for an event. `match` lists what the event must contain. An event that arrived earlier counts too, but only once. |
| `sleep` | Waits a number of seconds |

- `save` stores a result for later steps, for example `"${typed.role}"`.
- `timeout` sets how many seconds to wait for a command or an event.
- To use several peers, list their names in `peers` and add `peer` to each step.
  See `push.json`.

In Python, use the client directly:

```python
from peer.client import PeerClient

with PeerClient('127.0.0.1', 9021) as peer:
    peer.do('start_role', role='hid')
    peer.do('connect')
    peer.wait('ready', timeout=10)
```

## File transfer between two peers

BlueCaster cannot transfer files yet. For now, two peers can test each other.
The second peer takes BlueCaster's place on the virtual link:

The commands below leave out the folder `tools/emu/` and the Python to run them with.

```
debug_peer.py --port 9001 --control-port 9021
debug_peer.py --transport tcp-client:127.0.0.1:9001 --control-port 9022
peer_scenario.py --connect receiver=127.0.0.1:9021 --connect sender=127.0.0.1:9022 tools/emu/peer/scenarios/push.json
```

The peers use the Object Push Profile, the standard way to send a file over
classic Bluetooth.

## Using a real adapter or a second PC

{: .warning }
These steps are untested.

1. On the second PC, install the WinUSB driver for a spare Bluetooth adapter.
   Windows can no longer use that adapter afterwards.
2. Choose a random token of at least 12 characters and set it on both PCs:

   ```
   $env:BLUECASTER_PEER_TOKEN = '<token>'
   ```

3. Start the peer on the second PC, using that PC's IP address:

   ```
   debug_peer.py --transport usb:0 --listen 192.168.1.20 --keys peer-keys.json
   ```

4. Allow the control port through the second PC's firewall.
5. Send commands from the PC you are testing:

   ```
   python tools/emu/peer_scenario.py --connect 192.168.1.20:9021 my-scenario.json
   ```

In this setup, set `address` in `connect` and `push` to the Bluetooth address of
the PC you are testing.

{: .warning }
On a real adapter, BlueCaster passes the peer's input to Windows. The peer then
really types and clicks on the PC you are testing.

The token stops other people on the network from sending commands. The
connection is not encrypted, so use the peer only on a network you trust.

## Tests

```
python tools/emu/run_test.py --peer
```

| Case | What it checks | Needs |
| --- | --- | --- |
| `peer-unit` | Keys, file transfer packets, file names, the token | the Python environment |
| `peer-push` | Files between two peers arrive unchanged | the Python environment |
| `peer-typing`, `peer-typing-le` | BlueCaster passes on exactly the input the peer sent | a debug build |
| `peer-lights` | The keyboard lights arrive (test values from `--hid-leds`) | BlueCaster |
| `peer-dry-run` | With `--hci-tcp`, the settings cannot send input to Windows | BlueCaster |

For the exact comparison, `--hid-helper-record-file` writes the input to a file
instead of passing it to Windows. The option works only in debug builds and only
together with `--hci-tcp`.

## Not tested yet

- A real adapter, a second PC and commands over the network
- Both roles at the same time
- Pairing with a number: the peer always pairs without one
- File transfer with a phone or with Windows
