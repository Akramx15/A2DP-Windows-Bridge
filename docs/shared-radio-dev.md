---
title: Share with Windows (developer note)
layout: default
nav_exclude: true
english_only: true
---

# Share with Windows (experimental) - developer note

In developer mode, BlueCaster can share its adapter with Windows (**Tools > Peripherals**, shown once **Peripherals** is turned on under **Tools > Choose tools** and confirmed; beside BlueCaster's own keyboards and mice; without a usable Intel or MediaTek adapter, the section says so instead) while the classic audio stack owns the physical adapter. Select the adapter, scan for the peripherals (or type an address) and add them to the list, up to eight, then turn sharing on. Start a new classic connection and pair the peripherals in Windows Settings. Windows can have up to three connections at a time, LE and classic combined (`MAX_LINKS` in `hci-transport/src/shared/broker.rs`). Classic devices don't need to be on the list: Windows finds and connects to them as usual (see [Classic devices](#classic-devices)). Turn off **Share LE peripherals with Windows (Intel and MediaTek only)** to return to ordinary audio, including LE Audio, on the next connection. Sharing is for classic audio. While sharing is set up (developer mode, sharing on, peripherals listed), BlueCaster runs a classic-only stack, and LE Audio and hearing aids stay off (`Settings::le_audio` and `Settings::hearing_aids` both check `Settings::shared_radio`). **Connect Bluetooth keyboards and mice through BlueCaster** still gives the stack sole use of the adapter, so sharing pauses while that switch is on. Sharing works only with Intel adapters and the MediaTek chips that BlueCaster loads firmware into, on WinUSB or, while **Developer > Adapters > BlueCaster driver** is on, on BlueCaster's own driver (see [the driver method note](driver-method-dev.md)). The shared transport runs only these two firmware loaders before it opens the adapter. MediaTek support is not yet tested on hardware (#983). Turning developer mode off turns sharing off and hides the section; the list and the switch are kept for when it is on again.

The scan (`shared_radio.scan`) is a plain LE scan on BTstack, independent of LE Audio; beside a stream it uses a short scan window. Peripherals with a changing random address (resolvable or non-resolvable private) cannot be added: the broker matches peripherals by address.

When Windows connects through its accept list (its paired peripherals), the broker connects the listed peripheral that advertised last, and switches to another one that starts advertising while the first stays quiet (`RETARGET_QUIET`). The cancel and the switched connection are internal: Windows sees one connection attempt.

The section shows where sharing is: not running (it starts with the next classic connection), starting, waiting for Windows (the virtual controller is not attached yet), ready (pair or connect the peripherals in Windows), connected, or stopped with its error (usually usbip-win2 is missing; classic audio goes on). `hci-transport/src/shared.rs` reports it as `AdapterState::shared_radio`. Once a second the core also reports each peripheral (connected, RSSI, connection parameters, ACL counts) and how long packets took from their sender to the adapter (median and 99th percentile, classic audio and Windows separately). Diagnostics > Sharing shows them while sharing is on, with a two-minute chart of the 99th percentile. The window's side is `ui-model/src/view/shared_radio.rs` (the rules and their tests), `ui/src/screens/shared_radio.rs` (the Share with Windows section, on Tools > Peripherals) and `ui/src/screens/diagnostics/sharing_panel.rs`.

The Windows machine needs the signed usbip-win2 virtual host controller and its client in the default USBip installation directory. Installing BlueCaster does not change the Windows kernel driver configuration. Users install the regular BlueCaster package and use the existing core and UI.

The core opens the adapter itself, through the link it is bound to (`usb_backend`: WinUSB, or BlueCaster's own driver), and puts a broker (`hci-transport/src/shared/broker.rs`) between it, the classic audio stack and Windows: classic audio goes from the stack to the adapter on the stack's own thread. For the lifetime of the shared transport the core also serves Windows' side: a virtual USB Bluetooth controller (1209:BC03) over USB/IP on an ephemeral loopback port (`shared/usbip.rs`), which `usbip.exe attach` attaches once the radio's public address is known. The virtual controller answers Windows' initialization and settings itself (`shared/vhci.rs`, the answers of Bumble's controller it was first built on); everything that goes to the air the broker sends to the adapter. No other process or runtime takes part, apart from usbip-win2. The Intel or MediaTek firmware loader runs on a plain USB transport of the same link before the shared transport reopens the adapter. The broker keeps some of the adapter's data buffers for Windows (see [Data buffers](#data-buffers)). Rotating peripheral addresses, LE Audio sharing, and multiple physical adapters with identical USB IDs are outside the tested configuration.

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

## Other operating systems

Sharing works only on Windows. The broker, the virtual controller and the USB/IP server are the same code on every operating system, and their unit tests run on all of them. The emulated setup of the [debug peer](debug-peer.md) also works on Linux, where BlueCaster runs on its own Bluetooth stack instead of BTstack.

What is missing is a way to hand the virtual controller to Linux or macOS. BlueCaster has none yet, so with a real adapter, the shared radio refuses to open there. On Windows, `shared/presenter/windows.rs` does this job with usbip-win2. To support another system, add a `Presenter` for it in `shared/presenter.rs`. BlueCaster's own stack must also learn to share a real adapter: `stack.rs` in the core still refuses that, because the stack does not load the adapter's firmware before sharing starts.

## Build and test

To test sharing without hardware, use the [debug peer](debug-peer.md). It plays both the device (LE or classic) and Windows, and shows where the broker sent each packet. The page also explains what sharing does not support yet.

Sharing needs no build option: it is part of the core. Run `cargo test -p hci-transport` for the broker's routing, the virtual controller's answers, the USB/IP framing and the shared transport's open on both USB links, all hardware-independent. Hardware validation needs a controller on WinUSB (or on BlueCaster's own driver, once a signed driver exists), firmware for the controller, a classic audio receiver, a BLE peripheral and a classic keyboard or phone. Verify the chosen audio codec in BlueCaster, read actual peripheral input in Windows and send a file to the phone. Validate cold startup, disconnect/reconnect and disabling sharing separately.
