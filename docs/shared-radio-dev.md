---
title: Share with Windows (developer note)
layout: default
nav_exclude: true
english_only: true
---

# Share with Windows (experimental) - developer note

In developer mode, BlueCaster can share its adapter with Windows while the classic
audio stack owns the physical adapter. Windows can then use Bluetooth LE peripherals
and [classic devices](#classic-devices) through it. Sharing is for classic audio.

```mermaid
flowchart LR
    win["Windows'<br>Bluetooth stack"] <-->|"USB/IP<br>(usbip-win2)"| vc
    subgraph core["bluecaster-core.exe"]
        vc["Virtual<br>controller"] <--> broker["Broker"]
        stack["Classic<br>audio stack"] <--> broker
    end
    broker <--> ad["Adapter"]
    ad <-.-> hp["Headphones"]
    ad <-.-> per["Peripherals"]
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

Windows can have up to three connections at a time, LE and classic combined
(`MAX_LINKS` in `hci-transport/src/shared/broker.rs`). Classic devices don't need to be
on the list: Windows finds and connects to them as usual (see
[Classic devices](#classic-devices)).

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
- **ACL buffers.** The broker keeps some of the adapter's data buffers for Windows (see
  [Data buffers](#data-buffers)).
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

## Classic devices

Windows can search for classic devices, connect to them, pair with them and exchange data. The code is in `shared/broker/classic.rs`. So far only the emulator tests it, with a keyboard and mouse and with file transfers. Nobody has tried it with Windows and a real adapter yet.

**Who owns a device.** The adapter and a classic device have only one link and one link key between them, so each device belongs to either BlueCaster or Windows, with all its profiles. BlueCaster owns every device it is connected or connecting to, and every audio device saved in BlueCaster. Windows can have any other device. If BlueCaster connects to a device that Windows is using, the broker first ends Windows' link to it.

The broker sends each event to the owner of its handle. Pairing events have no handle, so the broker goes by the address. Commands for a device that the other side owns get Unknown Connection Identifier (0x02).

When the broker refuses Windows' Create Connection, the status gives the reason:

| Status | Reason |
| --- | --- |
| 0x0F, Unacceptable BD_ADDR | BlueCaster owns the device. This status applies only to that device. 0x0C would suggest trying again, and 0x0B would mean that Windows already has a link. |
| 0x0B, Connection Already Exists | Windows already has a link to the device, or is connecting to it |
| 0x09, Connection Limit Exceeded | Windows already has three connections |
| 0x0D, Limited Resources | The adapter has only one data buffer |
| 0x0C, Command Disallowed | BlueCaster is still starting the adapter |

**When Windows gets the radio.** Searches, connection attempts and name requests take airtime from audio. The broker accepts them at once and runs them one at a time:

- None starts while BlueCaster connects or starts its stream. This wait ends once audio has flowed for a second, and after 8 seconds at most. When a stream stops, the broker waits up to 3 seconds in case it restarts.
- When BlueCaster connects to a device, the broker ends a Windows search early, or cancels a connection attempt or name request and repeats it later. BlueCaster waits up to 4 seconds for the attempt or request to stop.
- While audio plays, a search takes at most 2.56 seconds, and the next one starts at least 20 seconds later.
- A connection attempt lasts at most 5.12 seconds. BlueCaster's own page timeout is much longer, and the adapter has only one setting for both.
- Anything that cannot start within 10 seconds fails. A search then ends with nothing found, so Windows always gets an answer (#983).

If BlueCaster is searching too, Windows gets the results of that search.

**Settings that both sides write.** The virtual controller keeps Windows' settings to itself: name, device class, scan settings, event mask and event filter. Three things reach further:

- The adapter's event mask also includes the events that Windows' links need.
- The adapter's inquiry mode follows the side that is searching.
- Pairing uses the Secure Simple Pairing and Secure Connections settings that BlueCaster gave the adapter. Until Windows turns on Secure Connections, the broker reports keys and encryption as they would be without it.

**Still missing: incoming connections.** When a classic device starts the connection, as a paired keyboard does when a key is pressed, the connection still goes to BlueCaster, not Windows. To change that, the broker has to:

- choose an owner for each Connection Request, for example by remembering which devices Windows paired
- combine both sides' page scan and inquiry scan settings, and their scan intervals
- decide whose name, device class and inquiry response data other devices see
- apply Windows' event filter, and its authentication and pairing settings, to Windows' devices only

Voice links need an owner too. The broker refuses voice links from devices that Windows owns.

## Data buffers

The adapter has a fixed number of buffers for outgoing data (ACL). `shared/broker/credits.rs` splits them so that Windows' data cannot hold up audio:

- Windows' share is a quarter of the buffers, at least one and at most three. BlueCaster is told that the adapter has only the rest. With 8 buffers, Windows gets 2 and BlueCaster 6.
- An adapter with one buffer leaves none for Windows, so Windows cannot connect.
- A separate pool for LE (MediaTek) is split too: Windows gets one buffer of it.
- Windows never has more packets in the adapter than its share. The rest wait in the broker until the adapter reports a packet as sent, or the link ends.

Windows is told of four classic buffers of the adapter's own size, up to 1021 bytes. This keeps the next packets ready in the broker.

## Known limits

- The headset microphone does not work while sharing: the shared transport carries no voice (SCO) audio.
- Classic devices cannot start a connection to Windows. Windows has to connect to them.
- Sharing starts only when at least one LE peripheral is listed, even if only classic devices are used.
- Any program on this PC can connect to the USB/IP port and see that a virtual controller is there. Only the usbip-win2 driver can attach the controller. BlueCaster refuses all other programs.
- The virtual controller is attached to Windows once per stack start. After Windows detaches it (`usbip detach`), sharing resumes only at the next stack start.
- Outside the tested configuration: rotating peripheral addresses, LE Audio sharing, and multiple physical adapters with identical USB IDs.

## Other operating systems

Sharing works only on Windows. The broker, the virtual controller and the USB/IP server are the same code on every operating system, and their unit tests run on all of them. The emulated setup of the [debug peer](debug-peer.md) also works on Linux, where BlueCaster runs on its own Bluetooth stack instead of BTstack.

What is missing is a way to hand the virtual controller to Linux or macOS. BlueCaster has none yet, so with a real adapter, the shared radio refuses to open there. On Windows, `shared/presenter/windows.rs` does this job with usbip-win2. To support another system, add a `Presenter` for it in `shared/presenter.rs`. BlueCaster's own stack must also learn to share a real adapter: `stack.rs` in the core still refuses that, because the stack does not load the adapter's firmware before sharing starts.

## Build and test

Sharing is part of the core and needs no build option.

**Without hardware:**

- The [debug peer](debug-peer.md) plays both the device (LE or classic) and Windows, and
  shows where the broker sent each packet. Its page also explains what sharing does
  not support yet.
- `cargo test -p hci-transport` covers the broker's routing, the virtual controller's
  answers, the USB/IP framing and the shared transport's open on both USB links.

**On hardware**, you need:

- a controller on WinUSB (or on BlueCaster's own driver, once a signed driver exists)
- firmware for the controller
- a classic audio receiver, a BLE peripheral and a classic keyboard or phone

Verify the chosen audio codec in BlueCaster, read actual peripheral input in Windows
and send a file to the phone. Validate cold startup, disconnect/reconnect and disabling
sharing separately.
