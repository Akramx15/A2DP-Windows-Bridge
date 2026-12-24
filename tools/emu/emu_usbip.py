"""A virtual USB Bluetooth adapter for Linux, in front of a virtual controller.

Linux only, as root. Plugs an adapter into the kernel's virtual USB port (module vhci-hcd, the USB/IP
interface): the kernel's own Bluetooth driver takes it as it takes a real one. The packets go to a
controller served as H4 over TCP, such as emu_sink.py's.

The interface is the one the kernel's documentation describes (Documentation/usb/usbip_protocol.rst):
a 48-byte header per request, big-endian, then the data. Only what a Bluetooth adapter without a voice
interface needs is here: control, events (interrupt IN 1) and ACL data (bulk IN 2, OUT 2).
"""

import os
import socket
import struct
import threading
import time

VID, PID = 0x1209, 0x0001  # pid.codes' test id
PORT_DIR = '/sys/devices/platform/vhci_hcd.0'
CLASS_DIR = '/sys/class/bluetooth'

SUBMIT, UNLINK, RET_SUBMIT, RET_UNLINK = 1, 2, 3, 4
EPIPE, ECONNRESET = 32, 104
EVENTS, DATA = 1, 2  # IN endpoints
PACKET_SIZE = {EVENTS: 16, DATA: 64}
H4_COMMAND, H4_ACL, H4_EVENT = 1, 2, 4

DEVICE = bytes([18, 1, 0, 2, 0xE0, 1, 1, 64]) + struct.pack('<HHH', VID, PID, 0x0100) + bytes([0, 0, 0, 1])


def _endpoint(address, kind, size, interval):
    return bytes([7, 5, address, kind]) + struct.pack('<H', size) + bytes([interval])


_INTERFACE = (bytes([9, 4, 0, 0, 3, 0xE0, 1, 1, 0]) + _endpoint(0x81, 3, 16, 1) + _endpoint(0x02, 2, 64, 0)
              + _endpoint(0x82, 2, 64, 0))
CONFIGURATION = bytes([9, 2]) + struct.pack('<H', 9 + len(_INTERFACE)) + bytes([1, 1, 0, 0xE0, 50]) + _INTERFACE


def h4_length(b):
    """The length of the H4 packet `b` starts with; None: not known yet"""
    if len(b) < 5:
        return None
    if b[0] == H4_ACL:
        return 5 + (b[3] | b[4] << 8)
    if b[0] == H4_EVENT:
        return 3 + b[2]
    raise ValueError(f'H4 packet type {b[0]}')


def controllers():
    """The names of the system's controllers ("hci0"), without their connections"""
    try:
        return {n for n in os.listdir(CLASS_DIR) if ':' not in n}
    except FileNotFoundError:
        return set()


class UsbAdapter:
    """Plugged in from the constructor to unplug(). `name` is the controller's name in the system."""

    def __init__(self, tcp_port, usb_port=0):
        self.usb_port = usb_port
        self.tcp = socket.create_connection(('127.0.0.1', tcp_port))
        self.tcp.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.waiting = {EVENTS: [], DATA: []}  # requests of the kernel for data to come
        self.ready = {EVENTS: [], DATA: []}    # USB packets no request has taken yet
        self.lock = threading.RLock()
        self.usb, kernel = socket.socketpair(socket.AF_UNIX, socket.SOCK_STREAM)
        before = controllers()
        threading.Thread(target=self._quiet, args=(self._serve_usb,), daemon=True).start()
        threading.Thread(target=self._quiet, args=(self._serve_tcp,), daemon=True).start()
        with kernel, open(f'{PORT_DIR}/attach', 'w') as f:
            f.write(f'{usb_port} {kernel.fileno()} 1 2')  # port, socket, device id, full speed
        deadline = time.time() + 15
        while not (new := controllers() - before):
            if time.time() > deadline:
                self.unplug()
                raise RuntimeError('the kernel made no Bluetooth controller of the virtual adapter (module btusb?)')
            time.sleep(0.05)
        self.name = new.pop()

    def unplug(self):
        """As pulled out"""
        try:
            with open(f'{PORT_DIR}/detach', 'w') as f:
                f.write(str(self.usb_port))
        except OSError:
            pass  # unplugged before
        for s in (self.usb, self.tcp):
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    @staticmethod
    def _quiet(serve):
        try:
            serve()
        except (EOFError, OSError):
            pass  # unplugged, or the controller is gone

    # Controller to system

    def _serve_tcp(self):
        b = b''
        while data := self.tcp.recv(65536):
            b += data
            while (n := h4_length(b)) and len(b) >= n:
                self._from_controller(b[0], b[1:n])
                b = b[n:]

    def _from_controller(self, kind, packet):
        endpoint = EVENTS if kind == H4_EVENT else DATA
        size = PACKET_SIZE[endpoint]
        with self.lock:
            self.ready[endpoint] += [packet[i:i + size] for i in range(0, len(packet), size)]
            self._deliver(endpoint)

    def _deliver(self, endpoint):
        while self.ready[endpoint] and self.waiting[endpoint]:
            self._answer(self.waiting[endpoint].pop(0), data=self.ready[endpoint].pop(0))

    # System to controller

    def _read(self, n):
        b = b''
        while len(b) < n:
            more = self.usb.recv(n - len(b))
            if not more:
                raise EOFError
            b += more
        return b

    def _answer(self, seq, status=0, data=b'', taken=None):
        length = len(data) if taken is None else taken
        with self.lock:
            self.usb.sendall(struct.pack('>IIIIIiiiii8x', RET_SUBMIT, seq, 0, 0, 0, status, length, 0, 0, 0) + data)

    def _serve_usb(self):
        acl = b''
        while True:
            header = self._read(48)
            command, seq, _, is_in, endpoint = struct.unpack('>IIIII', header[:20])
            if command == UNLINK:
                self._unlink(seq, struct.unpack('>I', header[20:24])[0])
                continue
            length = struct.unpack('>i', header[24:28])[0]
            out = self._read(length) if not is_in and length > 0 else b''
            if endpoint == 0:
                self._control(seq, header[40:48], out)
            elif is_in:
                with self.lock:
                    self.waiting[endpoint].append(seq)
                    self._deliver(endpoint)
            else:
                self._answer(seq, taken=len(out))
                acl += out
                while len(acl) >= 4 and len(acl) >= (n := 4 + (acl[2] | acl[3] << 8)):
                    self.tcp.sendall(bytes([H4_ACL]) + acl[:n])
                    acl = acl[n:]

    def _unlink(self, seq, request):
        with self.lock:
            found = any(request in waiting for waiting in self.waiting.values())
            for waiting in self.waiting.values():
                if request in waiting:
                    waiting.remove(request)
            self.usb.sendall(struct.pack('>IIIIIi24x', RET_UNLINK, seq, 0, 0, 0, -ECONNRESET if found else 0))

    def _control(self, seq, setup, out):
        kind, request, value, _, length = struct.unpack('<BBHHH', setup)
        if kind & 0x60 == 0x20 and kind & 0x80 == 0:  # class request: an HCI command
            self._answer(seq, taken=len(out))
            self.tcp.sendall(bytes([H4_COMMAND]) + out)
        elif (kind, request) == (0x80, 6):  # GET_DESCRIPTOR
            data = {1: DEVICE, 2: CONFIGURATION}.get(value >> 8)
            self._answer(seq, data=data[:length]) if data else self._answer(seq, -EPIPE)
        elif (kind, request) == (0x80, 0):  # GET_STATUS
            self._answer(seq, data=bytes(2)[:length])
        elif kind & 0x80 == 0 and request in (1, 3, 5, 9, 11):  # features, address, configuration, interface
            self._answer(seq)
        else:
            self._answer(seq, -EPIPE)
