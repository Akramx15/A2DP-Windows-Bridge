---
title: Windows BLE sharing (developer note)
layout: default
nav_exclude: true
english_only: true
---

# Windows BLE sharing (experimental) - developer note

In developer mode, BlueCaster can share Bluetooth LE peripherals with Windows
while the classic audio stack owns the physical adapter. Sharing is for classic
audio.

```mermaid
flowchart LR
    win["Windows'<br>Bluetooth stack"] <-->|"USB/IP<br>(usbip-win2)"| vc
    subgraph core["bluecaster-core.exe"]
        vc["Virtual<br>controller"] <--> broker["Broker"]
        stack["Classic<br>audio stack"] <--> broker
    end
    broker <--> ad["Adapter"]
    ad <-.-> hp["Headphones"]
    ad <-.-> per["LE peripherals"]
```

## Turning sharing on

The section is on **Tools > Peripherals**, beside BlueCaster's own keyboards and
mice. It appears once **Peripherals** is turned on under **Tools > Choose tools**
and confirmed. Without a usable Intel or MediaTek adapter, the section says so
instead.

1. Select the adapter.
2. Scan for the peripherals, or type an address, and add them to the list (up to
   eight).
3. Turn on **Share LE peripherals with Windows (Intel and MediaTek only)**.
4. Start a new classic connection and pair the peripherals in Windows Settings.

Windows connects up to three of them at a time (`MAX_LINKS` in
`hci-transport/src/shared/broker.rs`).

- **Turning the switch off** returns to ordinary audio, including LE Audio, on the
  next connection.
- **Turning developer mode off** turns sharing off and hides the section. The list
  and the switch are kept for when developer mode is on again.

The scan (`shared_radio.scan`) is a plain LE scan on BTstack, independent of LE
Audio. Beside a stream, it uses a short scan window. Peripherals with a changing
random address (resolvable or non-resolvable private) cannot be added, because the
broker matches peripherals by address.

### Effect on other features

- **LE Audio and hearing aids** stay off while sharing is set up (developer mode,
  sharing on, peripherals listed). BlueCaster then runs a classic-only stack.
  `Settings::le_audio` and `Settings::hearing_aids` both check
  `Settings::shared_radio`.
- **Connect Bluetooth keyboards and mice through BlueCaster** gives the stack sole
  use of the adapter, so sharing pauses while that switch is on.

## Requirements

- **Adapter**: an Intel adapter, or a MediaTek chip that BlueCaster loads firmware
  into. The shared transport runs only these two firmware loaders before it opens
  the adapter. On an MT7922 with 3.2.0-beta.1 (2026-12-20 and 2026-12-23, #983),
  sharing reached **Ready** and LDAC 990 kbps kept playing, but Windows did not
  accept the radio, so no peripheral could be paired.
- **Driver**: WinUSB, or BlueCaster's own driver while **Developer > Adapters >
  BlueCaster driver** is on (see [the driver method note](driver-method-dev.md)).
- **usbip-win2**: the signed virtual host controller and its client, in the default
  USBip installation directory. Installing BlueCaster does not change the Windows
  kernel driver configuration.

## How it works

No other process or runtime takes part, apart from usbip-win2.

- **Opening the adapter.** The Intel or MediaTek firmware loader runs first, on a
  plain USB transport. The shared transport then reopens the adapter. Both use the
  link the adapter is bound to (`usb_backend`: WinUSB or BlueCaster's own driver).
- **Broker** (`hci-transport/src/shared/broker.rs`). The broker sits between the
  adapter, the classic audio stack and Windows. Classic audio goes from the stack
  to the adapter on the stack's own thread.
- **Virtual controller.** For the lifetime of the shared transport, the core serves
  a virtual USB Bluetooth controller (1209:BC03) over USB/IP on an ephemeral
  loopback port (`shared/usbip.rs`). `usbip.exe attach` attaches it once the
  radio's public address is known.
- **Windows' commands.** The virtual controller answers Windows' initialization and
  settings itself (`shared/vhci.rs`, the answers of Bumble's controller it was
  first built on). The broker sends everything that goes to the air to the adapter.
- **ACL buffers.** The broker reserves one of the adapter's ACL buffers for Windows
  in the BR/EDR pool, which Intel also uses for LE traffic. When the controller has
  a separate LE pool (MediaTek), the broker reserves one buffer there too.
- **Connections through the accept list.** When Windows connects to its paired
  peripherals this way, the broker connects the listed peripheral that advertised
  last. It switches to another one that starts advertising while the first stays
  quiet (`RETARGET_QUIET`). The cancel and the switched connection are internal:
  Windows sees one connection attempt.

### Status

The section shows one of these states, which `hci-transport/src/shared.rs` reports
as `AdapterState::shared_radio`:

| State | Meaning |
|:--|:--|
| Not running | Sharing starts with the next classic connection |
| Starting | |
| Waiting for Windows | The virtual controller is not attached yet |
| Ready | Pair or connect the peripherals in Windows |
| Connected | |
| Stopped, with its error | Usually usbip-win2 is missing. Classic audio continues |

Once a second, the core also reports:

- each peripheral: connected, RSSI, connection parameters, ACL counts
- how long packets took from their sender to the adapter: median and 99th
  percentile, classic audio and Windows separately

**Diagnostics > Sharing** shows these values while sharing is on, with a two-minute
chart of the 99th percentile.

| Part of the window | File |
|:--|:--|
| The rules and their tests | `ui-model/src/view/shared_radio.rs` |
| The Share with Windows section on **Tools > Peripherals** | `ui/src/screens/shared_radio.rs` |
| **Diagnostics > Sharing** | `ui/src/screens/diagnostics/sharing_panel.rs` |

## Known limits

- The headset microphone does not work while sharing: the shared transport carries no voice (SCO) audio.
- Any program on this PC can connect to the USB/IP port and see that a virtual controller is there. Only the usbip-win2 driver can attach the controller. BlueCaster refuses all other programs.
- The virtual controller is attached to Windows once per stack start. After Windows detaches it (`usbip detach`), sharing resumes only at the next stack start.
- Outside the tested configuration: classic Bluetooth peripherals, rotating peripheral addresses, LE Audio sharing, and multiple physical adapters with identical USB IDs.

## Build and test

Sharing is part of the core and needs no build option.

**Without hardware:**

- The [debug peer](debug-peer.md) plays both the LE keyboard or mouse and Windows, and
  shows where the broker sent each packet. Its page also explains what sharing does
  not support yet.
- `cargo test -p hci-transport` covers the broker's routing, the virtual controller's
  answers, the USB/IP framing and the shared transport's open on both USB links.

**On hardware**, you need:

- a controller on WinUSB (or on BlueCaster's own driver, once a signed driver exists)
- firmware for the controller
- a classic audio receiver and a BLE peripheral

Verify the chosen audio codec in BlueCaster and read actual peripheral input in
Windows. Validate cold startup, disconnect/reconnect and disabling sharing separately.
