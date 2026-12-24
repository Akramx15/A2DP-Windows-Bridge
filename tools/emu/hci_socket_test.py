"""End-to-end test of `bluecaster-core --hci-socket`: an adapter used through the system's driver (Linux).

    sudo env BLUECASTER_EMU_VENV=... python tools/emu/hci_socket_test.py [case ...]

The kernel gets a virtual USB Bluetooth adapter (emu_usbip.py) with emu_sink.py's controller behind it.
The real core opens it with the real helper, as a user without rights, and streams the test tone to the
virtual headphones. Both captures are checked as run_test.py checks its sbc case.

It needs:
  - Linux and root (to plug in the adapter, set the helper's capability and turn the controller on);
  - the kernel modules bluetooth, btusb and vhci-hcd (Ubuntu: package linux-modules-extra-$(uname -r));
  - setcap (package libcap2-bin) and a temporary folder that is not mounted nosuid (TMPDIR);
  - release builds of bluecaster-core and bluecaster-hci-open, and what run_test.py needs: the virtual
    environment (setup_env.py) and the decoder tool.
hci_socket_test.sh runs it in a virtual machine, for a system without these modules' devices (WSL) or
to leave the computer's own Bluetooth alone.
"""

import argparse
import ctypes
import errno
import fcntl
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

import run_test
from emu_usbip import CLASS_DIR, UsbAdapter

HELPER = 'bluecaster-hci-open'
INSTALLED = ['/usr/libexec/bluecaster', '/usr/local/libexec/bluecaster']
NOBODY = 65534
# The calls Bluetooth tools turn a controller on with, and take it with
HCI_DEVICE_UP, HCI_DEVICE_DOWN = 0x400448C9, 0x400448CA
AF_BLUETOOTH, HCI, USER_CHANNEL = 31, 1, 1

TEXT = {
    'permission': 'BlueCaster needs permission to use the Bluetooth adapter.',
    'busy': 'The Bluetooth adapter is in use. Turn off Bluetooth in your system settings',
    'blocked': 'Bluetooth is turned off. Turn off airplane mode or turn on Bluetooth',
    'helper': "BlueCaster's helper program is missing or out of date.",
    'none': 'No Bluetooth adapter found.',
}


def hci_socket():
    return socket.socket(AF_BLUETOOTH, socket.SOCK_RAW, HCI)


def switch(name, call):
    """None, or the name of the error"""
    with hci_socket() as s:
        try:
            fcntl.ioctl(s, call, int(name[3:]))
        except OSError as e:
            return errno.errorcode.get(e.errno, str(e.errno))
    return None


def turn_on(name):
    return switch(name, HCI_DEVICE_UP)


def take_channel(name):
    """The controller's user channel, held as another program would"""
    s = hci_socket()
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.bind(s.fileno(), struct.pack('=HHH', AF_BLUETOOTH, int(name[3:]), USER_CHANNEL), 6) != 0:
        raise OSError(ctypes.get_errno(), 'user channel')
    return s


class Bench:
    """A sink, the adapter in front of it, and the core's own folder"""

    def __init__(self, args, case, helper='capability'):
        self.args, self.failures, self.notes, self.skipped = args, [], [], None
        self.out = os.path.join(args.out, case)
        shutil.rmtree(self.out, ignore_errors=True)
        os.makedirs(self.out)
        # The core's user must reach it, and write its files
        self.temp = tempfile.mkdtemp(prefix='bluecaster-hci-')
        os.chmod(self.temp, 0o755)
        self.core = shutil.copy(args.bluecaster, self.temp)
        if helper:
            copy = shutil.copy(args.helper, self.temp)
            if helper == 'capability':
                subprocess.run(['setcap', 'cap_net_admin+ep', copy], check=True)
        self.user_dir = os.path.join(self.temp, 'user')
        os.mkdir(self.user_dir)
        os.chown(self.user_dir, NOBODY, NOBODY)
        self.sink = self.adapter = None
        try:
            self.plug_in('sink')
        except BaseException:
            self.close()
            raise

    def plug_in(self, files):
        """An adapter, with headphones of its own in reach"""
        if self.sink:
            self.sink.terminate()
            self.sink.wait(10)
        port = run_test.free_port(self.args.base_port)
        self.sink = run_test.start_sink(port, os.path.join(self.out, f'{files}.pklg'),
                                        os.path.join(self.out, f'{files}.log'))
        self.adapter = UsbAdapter(port)
        self.name = self.adapter.name
        time.sleep(3)  # the driver sets the controller up

    def close(self):
        if self.adapter:
            self.adapter.unplug()
        if self.sink:
            self.sink.terminate()
            self.sink.wait(10)
        for f in os.listdir(self.user_dir):
            if f.endswith(('.pklg', '.log')):
                shutil.copy(os.path.join(self.user_dir, f), self.out)
        shutil.rmtree(self.temp, ignore_errors=True)

    def check(self, ok, text):
        if not ok:
            self.failures.append(text)

    def start(self, run='bluecaster', name=None, duration=None):
        """The core, as a user without rights; its output is <run>.log"""
        self.log_path = os.path.join(self.user_dir, f'{run}.log')
        env = {'PATH': '/usr/bin:/bin', 'HOME': self.user_dir, 'LANG': 'C.UTF-8',
               'BLUECASTER_CONFIG_DIR': os.path.join(self.user_dir, 'config')}
        command = [self.core, '--cli', '--hci-socket', name or self.name, '-d', run_test.SINK_ADDRESS, '-c', 'sbc',
                   '--test-tone', '--duration', str(duration or self.args.duration), '--hci-capture-keep', 'audio',
                   '--hci-capture', os.path.join(self.user_dir, f'{run}.pklg')]
        with open(self.log_path, 'w', encoding='utf-8') as log:
            return subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, env=env,
                                    cwd=self.user_dir, user=NOBODY, group=NOBODY, extra_groups=[])

    def log(self):
        return run_test.read_text(self.log_path)

    def end(self, core, limit):
        """Its exit code; 'timeout' if it had to be killed"""
        try:
            return core.wait(limit)
        except subprocess.TimeoutExpired:
            core.kill()
            core.wait()
            return 'timeout'

    def streaming(self, core):
        """Waits until the core streams, and two seconds more"""
        deadline = time.time() + 40
        while '[Streaming]' not in self.log():
            if core.poll() is not None or time.time() > deadline:
                self.failures.append('no stream')
                return False
            time.sleep(0.05)
        time.sleep(2)
        return True

    def refused(self, text, name=None):
        """A core that must end by itself with this message"""
        began = time.time()
        rc = self.end(self.start(name=name), 60)
        self.check(rc not in (0, 'timeout'), f'exit {rc}, expected an error')
        log = self.log()
        self.check(TEXT[text] in log, f'the message "{TEXT[text]}" is missing')
        self.check('[Streaming]' not in log, 'streamed')
        shown = next((line.strip() for line in log.splitlines() if TEXT[text] in line), None)
        self.notes.append(f'exit {rc} after {time.time() - began:.1f} s: {shown}')

    def streams(self, run='bluecaster'):
        """A core that must stream to its end"""
        rc = self.end(self.start(run), self.args.duration + 60)
        self.check(rc == 0, f'BlueCaster exited with {rc} (see {run}.log)')
        self.check("opened through the system's driver" in self.log(), 'not opened through the driver')

    def comes_back(self):
        """The system has the controller again: listed, and it can be turned on"""
        self.check(os.path.exists(f'{CLASS_DIR}/{self.name}'), f'{self.name} is gone')
        # Off and on: "on already" would be no proof
        deadline = time.time() + 5
        while (error := switch(self.name, HCI_DEVICE_DOWN) or turn_on(self.name)) and time.time() < deadline:
            time.sleep(0.1)
        self.check(error is None, f'the system cannot turn the controller on: {error}')
        self.notes.append(f'afterwards the system turns {self.name} on: {error or "yes"}')

    def compare(self):
        """Both captures, as run_test.py's sbc case"""
        self.close()
        reports = {}
        for side, capture, extra in (('sent', 'bluecaster.pklg', []), ('received', 'sink.pklg', ['--received'])):
            text = subprocess.run([self.args.decoder, os.path.join(self.out, capture), '-o',
                                   os.path.join(self.out, side)] + extra, capture_output=True, text=True,
                                  encoding='utf-8', errors='replace').stdout
            with open(os.path.join(self.out, f'{side}_report.txt'), 'w', encoding='utf-8') as f:
                f.write(text)
            r = reports[side] = run_test.parse_report(text)
            self.notes += [f'{side}: {line}' for line in text.splitlines() if line.startswith('RESULT')]
            self.check(r['streams'] == 1, f'{side}: {r["streams"]} streams')
            self.check(re.match(run_test.CONFIG_PATTERN['sbc'], r['config'] or ''), f'{side}: "{r["config"]}"')
            self.check(r['result_ok'], f'{side}: {r["problems"]}')
        sent, received = reports['sent'], reports['received']
        self.check((sent['packets'], sent['frames']) == (received['packets'], received['frames']),
                   f'sent {sent["packets"]} / {sent["frames"]}, received {received["packets"]} / {received["frames"]}')
        self.check((sent['audio_s'] or 0) >= 0.9 * self.args.duration, f'only {sent["audio_s"]} s of audio')
        self.notes.append(f'{sent["packets"]} packets, {sent["frames"]} frames, {sent["audio_s"]} s')
        if not (sent['wav'] and received['wav']):
            self.failures.append('no decoded WAV')
            return
        with open(sent['wav'], 'rb') as a, open(received['wav'], 'rb') as b:
            self.check(a.read() == b.read(), 'decoded audio differs between sent and received side')
        ok, notes = run_test.tone_check(received['wav'])
        self.check(ok, f'test tone not found: {notes}')
        self.notes.append(notes)


def stream(b):
    b.streams()
    b.comes_back()
    b.compare()


def powered_on(b):
    """On already, and something turns it on again and again, as the system's Bluetooth service may"""
    b.check(turn_on(b.name) in (None, 'EALREADY'), 'the controller does not turn on')
    results, stop = {}, threading.Event()

    def again():
        while not stop.is_set():
            r = turn_on(b.name) or 'turned on'
            results[r] = results.get(r, 0) + 1
            time.sleep(0.01)
    thread = threading.Thread(target=again)
    thread.start()
    try:
        b.streams()
    finally:
        stop.set()
        thread.join()
    b.notes.append(f'turned on meanwhile: {results}')
    b.check(sum(n for r, n in results.items() if r != 'turned on') > 0, 'nothing was refused')
    b.compare()


def busy(b):
    switch(b.name, HCI_DEVICE_DOWN)  # has to be off to be taken
    with take_channel(b.name):
        b.refused('busy')


def blocked(b):
    folder = '/sys/class/rfkill'
    switches = [os.path.join(folder, s) for s in (os.listdir(folder) if os.path.isdir(folder) else [])]
    own = [s for s in switches if run_test.read_text(os.path.join(s, 'name')).strip() == b.name]
    if not own:
        b.skipped = 'the kernel has no wireless switch for the controller'
        return
    with open(os.path.join(own[0], 'soft'), 'w') as f:
        f.write('1')
    b.refused('blocked')


def unplug(b):
    """Unplugged for good: the core tries to reconnect, then gives up"""
    core = b.start(duration=300)
    if b.streaming(core):
        b.adapter.unplug()
        began = time.time()
        rc = b.end(core, 120)
        b.notes.append(f'exit {rc}, {time.time() - began:.1f} s after the unplug')
        b.notes += [f'shown: {line}' for line in b.log().splitlines() if line.startswith('[')][-3:]
        b.check(rc != 'timeout', 'did not give up')
        b.check('the Bluetooth adapter stopped working' in b.log(), 'the unplug was not noticed')
        b.check('panicked' not in b.log(), 'a panic')
    b.end(core, 0)


def replug(b):
    """Plugged in again after a few seconds: the stream goes on"""
    core = b.start(duration=60)
    if b.streaming(core):
        b.adapter.unplug()
        time.sleep(6)
        b.plug_in('sink-again')
        deadline = time.time() + 40
        while 'reconnected on attempt' not in b.log() and core.poll() is None and time.time() < deadline:
            time.sleep(0.1)
        b.check('reconnected on attempt' in b.log(), f'did not reconnect (plugged in again as {b.name})')
        b.notes.append(f'plugged in again as {b.name}: ' + next(
            (line.split('INFO')[-1].strip() for line in b.log().splitlines() if 'reconnected on' in line), 'nothing'))
    b.end(core, 0)


def killed(b):
    core = b.start('killed', duration=60)
    if b.streaming(core):
        core.send_signal(signal.SIGKILL)
        core.wait()
        time.sleep(3)
        downs = run_test.read_text(os.path.join(b.out, 'sink.log')).count('link down')
        b.notes.append(f'3 s after the kill the headphones have lost the link: {"yes" if downs else "no"}')
        b.comes_back()
        b.streams()
    b.end(core, 0)


CASES = {  # name: (what the core finds beside it, the case)
    'stream': ('capability', stream),
    'powered-on': ('capability', powered_on),
    'busy': ('capability', busy),
    'blocked': ('capability', blocked),
    'missing': ('capability', lambda b: b.refused('none', 'hci99')),
    'unplug': ('capability', unplug),
    'replug': ('capability', replug),
    'killed': ('capability', killed),
    # Only where no helper is installed
    'no-capability': ('plain', lambda b: b.refused('permission')),
    'no-helper': (None, lambda b: b.refused('helper')),
    # Only where one is: the core finds it by itself
    'installed': (None, stream),
}


def main():
    release = os.path.join(os.environ.get('CARGO_TARGET_DIR', os.path.join(run_test.REPO, 'target')), 'release')
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('cases', nargs='*', metavar='case', help=f'default: all of {", ".join(CASES)}')
    parser.add_argument('--bluecaster', default=os.path.join(release, 'bluecaster-core'))
    parser.add_argument('--helper', default=os.path.join(release, HELPER))
    parser.add_argument('--build-dir', default=os.path.join(run_test.REPO, 'build'))
    parser.add_argument('--decoder', help='default: the one of --build-dir')
    parser.add_argument('--out', default=os.path.join(run_test.HERE, 'out', 'hci-socket'))
    parser.add_argument('--duration', type=int, default=5)
    parser.add_argument('--base-port', type=int, default=9101)
    args = parser.parse_args()
    args.decoder = args.decoder or run_test.decoder_path(args.build_dir, 'Release')
    args.out = os.path.abspath(args.out)
    if unknown := set(args.cases) - set(CASES):
        parser.error(f'unknown case {" ".join(sorted(unknown))}')
    if not sys.platform.startswith('linux') or os.geteuid() != 0:
        sys.exit('This test needs Linux and root')
    for module in ('bluetooth', 'btusb', 'vhci-hcd'):
        subprocess.run(['modprobe', module], check=False)
    if not os.path.exists('/sys/devices/platform/vhci_hcd.0/attach'):
        sys.exit('The kernel has no virtual USB port (module vhci-hcd)')
    for path in (args.bluecaster, args.helper, args.decoder):
        if not os.path.exists(path):
            sys.exit(f'{path} is missing')

    installed = any(os.path.exists(os.path.join(d, HELPER)) for d in INSTALLED)
    failed = []
    for case in args.cases or CASES:
        beside, body = CASES[case]
        if case in ('no-capability', 'no-helper', 'installed') and installed != (case == 'installed'):
            print(f'{case}: skipped, {"a" if installed else "no"} helper is installed', flush=True)
            continue
        print(f'{case} ...', flush=True)
        bench = Bench(args, case, beside)
        try:
            body(bench)
        finally:
            bench.adapter.unplug()
            if os.path.isdir(bench.temp):
                bench.close()
        for note in bench.notes:
            print(f'    {note}')
        for failure in bench.failures:
            print(f'    - {failure}')
        result = 'FAIL' if bench.failures else f'SKIPPED, {bench.skipped}:' if bench.skipped else 'PASS'
        print(f'  {result}  {case}', flush=True)
        if bench.failures:
            failed.append(case)
        time.sleep(1)  # the virtual port is free again
    print(f'\nFailed: {" ".join(failed)}' if failed else '\nNo failures')
    sys.exit(1 if failed else 0)


if __name__ == '__main__':
    main()
