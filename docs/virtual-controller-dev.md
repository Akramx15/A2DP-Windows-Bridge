---
title: Virtual Bluetooth controllers (developer note)
layout: default
nav_exclude: true
english_only: true
---

# Virtual Bluetooth controllers (developer note)

`bluecaster-emu` provides Bluetooth adapters that exist only in software. Each
adapter listens on a TCP port and speaks H4, the serial form of HCI. All
adapters in the same process can reach each other over a virtual link. Tests use
them to run BlueCaster without Bluetooth hardware, on Windows, Linux and macOS.

This is the first step toward replacing the Python emulator in `tools/emu`.
The Python peers are still in use, and most tests still run in Python. So far, only BR/EDR
(classic Bluetooth) is implemented.

| Part | Contents |
|---|---|
| `tools/bt-virtual-controller` | The controllers and the link, as a library. It has no threads, sockets or clock: the caller supplies the current time. |
| `tools/bluecaster-emu` | The program: TCP ports, HCI captures and the control channel. |

The library shares no code, not even constants, with BTstack or BlueCaster's
own stack. A mistake in a stack therefore cannot hide behind the same
mistake in the emulator. The program uses `bt-hci`, but only to write captures.

## Running it

```
cargo run -p bluecaster-emu -- \
    --controller 9001 00:A2:D0:00:00:01 --capture first.pklg \
    --controller 9002 00:A2:D0:00:00:04 \
    --control 9100
```

The program prints `READY` followed by the addresses in use. Port 0 picks a
free port. `--capture` and `--secure-connections` apply to the preceding
`--controller`.

Connect BlueCaster with `--hci-tcp 127.0.0.1:9001`, or a Bumble host with the
transport `tcp-client:127.0.0.1:9001`. When a host disconnects, its adapter
behaves as if it had been unplugged.

[`bluecaster-emu-test`](emu-test-dev.md) runs two copies of BlueCaster against
each other on these controllers. The Python tests can use them, too:

```
python tools/emu/run_test.py --sink b2b-sbc b2b-opus b2b-aptxhd --rust-controller PATH
python tools/emu/stack_smoke.py --decoder PATH --rust-controller PATH
```

`PATH` after `--rust-controller` is the `bluecaster-emu` executable. Without
that option, the tests use Bumble's controllers as before.

## Control channel

The control channel carries one JSON object per line over TCP, with the same
conventions as `tools/emu/peer/control.py`:

```
-> {"id": 1, "cmd": "install", "controller": 0, "kind": "refused", "opcode": "0x0405", "status": 11, "times": 1}
<- {"id": 1, "ok": true, "result": {"fault": 1}}
<- {"event": "fault", "seq": 7, "time": 1.25, "controller": 0, "fault": 1, "kind": "refused"}
```

The channel listens on 127.0.0.1 unless you give another address. Any other
address requires a token (`--token` or `BLUECASTER_EMU_TOKEN`). With a token,
the first line must be `{"id": 0, "cmd": "auth", "token": "..."}`.

| Command | Arguments | Result |
|---|---|---|
| `controllers` | | The state and counters of every controller |
| `state` | `controller` | The same for one controller |
| `install` | `controller`, `kind`, the fault's own arguments, `times`, `lasts` | The number of the new fault rule |
| `remove` | `fault` | Whether the rule was still active |
| `faults` | | The active rules |
| `subscribe`, `unsubscribe` | | Turns events on or off for this client |

`controller` is a number, starting at 0, or a Bluetooth address. Times are in
seconds. `times` limits how many times a rule applies, and `lasts` limits how
long the rule stays active.

| Fault | Arguments | Effect |
|---|---|---|
| `no_answer` | `opcode` | The command gets no answer. |
| `no_outcome` | `opcode` | The command is accepted, but its result never arrives. Example: a role switch that never happens. |
| `late_answer` | `opcode`, `by` | The command is carried out and answered late. |
| `late_outcome` | `opcode`, `by` | The command is accepted at once and carried out late. Example: a slow disconnect. |
| `refused` | `opcode`, `status` | The command fails with this error code. |
| `late_event` | `event`, `by` | An event arrives after the packets that follow it. Example: data before Encryption Change. |
| `pages_unanswered` | `reported_after` (optional) | The controller ignores pages, like headphones that are restarting. |
| `authentication_collision` | `peer` (optional) | Authentication fails with error 0x2A. |
| `encryption_collision` | `peer`, `peer_encrypts_after` (both optional) | Encryption fails with error 0x2A. The peer can encrypt the link later. |
| `hang` | `lasts`, `ends_links` (optional) | The controller neither sends nor receives. |

## What is modelled

A test in `tools/bt-virtual-controller/tests` covers each of these:

| Area | Tests |
|---|---|
| The startup sequences of both stacks, settings, event mask, unknown and malformed commands | `init.rs` |
| Inquiry, remote names, paging, crossed pages, accept, reject, cancel and timeouts | `connection.rs` |
| Data in both directions, role switch, sniff mode, link policy, supervision timeout, link quality, remote features and version | `connection.rs` |
| Just Works, numeric comparison, passkey entry, link keys, encryption and key size, Secure Connections | `security.rs` |
| Every fault, full buffers and flushing | `faults.rs` |

## What is simplified or missing

- **Cryptography.** The controllers make up link keys and compare them
  directly. Data is not encrypted.
- **Radio.** There is no packet loss, no bandwidth limit and no air time. A
  buffer is free as soon as the peer has the packet. Sniff mode changes the
  reported mode, but not the timing.
- **Lost links.** When a host disconnects or sends a reset, its peers lose the
  link at once. Real peers notice only at the supervision timeout.
- **Crossed pages.** When both sides page each other, the page from the higher
  address always wins. In reality, chance decides.
- **Not implemented:** LE, SCO, eSCO, ISO, PIN pairing, out-of-band pairing,
  QoS, stored link keys, flow control from controller to host, and vendor
  commands. Unknown commands get Command Complete with "Unknown HCI Command".

To add LE, SCO or ISO, add its messages in `message.rs`, a module for its
commands in `controller/`, and its packet type in `Link::from_host`.

## Plan for replacing Python

Python code is removed only when the same cases pass without it, with the same
checks.

1. Virtual controllers for BR/EDR, with the Python peers and runners (done).
2. A test runner in Rust (started, see
   [Porting status](emu-test-dev.md#porting-status)).
3. Peers for keyboards, mice, gamepads and Object Push.
4. A2DP peers: headphones, phones and earbuds with vendor protocols.
5. SCO in the controllers, and hands-free peers.
6. LE in the controllers: pairing, cross-transport keys, a GATT server and
   hearing aids.
7. ISO in the controllers: LE Audio and Auracast.
8. The remaining cases, then the removal of the Python code.
