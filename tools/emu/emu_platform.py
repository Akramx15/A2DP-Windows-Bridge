"""What differs between Windows and POSIX (Linux, macOS) for the scripts of
tools/emu (standard library only)."""

import os

HERE = os.path.dirname(os.path.abspath(__file__))
WINDOWS = os.name == 'nt'

# bluecaster-core options whose cases run on Windows only so far -> why. Cases that
# use one are skipped elsewhere.
WINDOWS_ONLY_OPTIONS = {
    '--ipc': 'the IPC client of these tests only opens a named pipe',
    '--session-agent': 'the session agent talks to the core over a named pipe',
    '--capture-agent': 'the session agent talks to the core over a named pipe',
    '--hid-helper-record': 'the input helper is a Windows process with a named pipe',
}


def venv_dir():
    """The virtual environment: BLUECASTER_EMU_VENV, or tools/emu/.venv"""
    return os.path.abspath(os.environ.get('BLUECASTER_EMU_VENV') or os.path.join(HERE, '.venv'))


def venv_python():
    return os.path.join(venv_dir(), *(('Scripts', 'python.exe') if WINDOWS else ('bin', 'python')))


def exe(name):
    """The file name of a program"""
    return name + '.exe' if WINDOWS else name


def decoder_path(build_dir, config):
    """Where CMake puts bluecaster_decode: Visual Studio builds have a folder
    per configuration, Makefile and Ninja builds do not"""
    folder = os.path.join(build_dir, 'a2dp_decode')
    return os.path.join(folder, config, exe('bluecaster_decode')) if WINDOWS else os.path.join(folder, 'bluecaster_decode')


def needs_windows(bluecaster_args):
    """Why a case with these bluecaster-core arguments cannot run on this
    system, or None"""
    if WINDOWS:
        return None
    return next((f'needs Windows: {why}' for option, why in WINDOWS_ONLY_OPTIONS.items() if option in bluecaster_args),
                None)
