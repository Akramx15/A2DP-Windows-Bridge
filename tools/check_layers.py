#!/usr/bin/env python3
"""Checks the layers of the workspace (docs/architecture.md, Crate Structure).

A crate's layer is its folder: crates/<layer>/<crate>, or app/src/<program>
for the programs. Two rules hold for every crate's own dependencies
([dependencies], with those for one target only; not dev- or
build-dependencies):

1. A crate depends on crates of its own layer and of the layers ALLOWED lists.
2. Only the crates that own a part of the operating system (OS_LAYERS,
   OS_CRATES) depend on win-sys, windows or wasapi. Any other crate takes what
   it needs through a hook or a trait that such a crate fills in.

A dependency that breaks a rule fails the check, unless EXCEPTIONS lists it
with its reason. An exception that nothing uses any more fails too, so the
list only holds what is there.

Reads the manifests only (cargo metadata --no-deps): no build, no network, no
submodules. Usage: python tools/check_layers.py
Exit status is 1 if a rule is broken.
"""
# SPDX-License-Identifier: Apache-2.0 OR MIT

import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Audio passes through the layers in this order: audio, codecs, processing,
# profiles, stack, transport. A layer may use the ones before it. The stack
# drives the transports, so there the later layer is the one used.
ALLOWED = {
    "audio": set(),
    "codecs": {"audio"},
    "processing": {"audio", "codecs"},
    "profiles": {"audio", "codecs", "processing"},
    # Not the codecs: the stack knows none (see the exception below)
    "stack": {"audio", "processing", "profiles", "transport"},
    "transport": set(),
    # Runs the audio devices in the user's session (session-host)
    "platform": {"audio"},
    "app": {"audio", "codecs", "processing", "profiles", "stack", "transport", "platform"},
    # Developer tools (tools/<name>)
    "tools": {"app"},
}

# The crates and programs of the operating system's Rust APIs
OS_APIS = {"win-sys", "windows", "windows-core", "windows-sys", "wasapi"}
# Who may use them: the platform layer, and of the other layers the crates
# that own a device or a program
OS_LAYERS = {"platform"}
OS_CRATES = {
    "audio-capture",
    "audio-devices",
    "audio-render",
    "hci-transport",
    "bluecaster-core-exe",
    "bluecaster-driver",
    "bluecaster-ui",
}

# (crate, dependency): why it is allowed
EXCEPTIONS = {
    # --- Against the order of the layers
    ("audio-render", "dsp"): "the microphone's noise gate and limiter run where it is played",
    ("media-queue", "le-audio"): "the queues carry LE Audio's SDUs, whose types are there",
    ("pipeline", "le-audio"): "the encode thread packs LE Audio's SDUs, whose layout is there",
    ("auracast", "bt-api"): "reaches the stack only through its neutral API",
    ("vendor-control", "bt-api"): "reaches the stack only through its neutral API",
    ("vendor-control", "bt-chips"): "names the company of a headphone's Device ID",
    ("vendor-control", "ipc"): "reports battery, EQ and noise control as the protocol's types",
    ("bt-host", "a2dp-caps"): "the developer overrides only",
    # --- The platform layer uses plain data of other layers
    ("win-sys", "driver-info"): "fills in what is known of a USB device and its driver",
    ("os-api", "driver-info"): "its USB devices and their drivers are that data",
    ("os-host", "driver-info"): "implements os-api, whose USB devices are that data",
    ("win-sys", "hid-types"): "the inputs it injects",
    ("session-host", "le-audio"): "the media control model it fills in from Windows' players",
    # --- The operating system outside the crates that own it
    ("pcm-link", "win-sys"): "is shared memory and a wake event between two processes",
    ("hid-input", "win-sys"): "passes keys and mouse moves to Windows (LocalSink)",
    ("input-helper", "win-sys"): "is a process of its own that passes input to Windows",
    ("bluecaster-core", "win-sys"): "the application: adapters, power, Wi-Fi, diagnostics; fills in the hooks",
    ("ui-host", "win-sys"): "the window's process: pipes, single instance, updates",
}


def layer(package, root):
    """The layer of a workspace package, from its folder"""
    parts = os.path.relpath(package["manifest_path"], root).replace("\\", "/").split("/")
    return parts[1] if parts[0] == "crates" else parts[0]


def main():
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE,
    ).stdout
    meta = json.loads(out)
    layers = {p["name"]: layer(p, meta["workspace_root"]) for p in meta["packages"]}
    errors = []
    used = set()
    checked = 0
    for name in sorted(n for n, l in layers.items() if l not in ALLOWED):
        errors.append(f"{name}: its folder is of no known layer ({layers[name]})")
    for package in meta["packages"]:
        name, own = package["name"], layers[package["name"]]
        if own not in ALLOWED:
            continue
        for dependency in sorted({d["name"] for d in package["dependencies"] if d["kind"] is None}):
            checked += 1
            broken = None
            if dependency in OS_APIS:
                if own not in OS_LAYERS and name not in OS_CRATES:
                    broken = "only the crates that own a part of the operating system may use it"
            elif dependency in layers:
                to = layers[dependency]
                if to != own and to not in ALLOWED[own]:
                    broken = f"the {own} layer may not use the {to} layer"
            if broken is None:
                continue
            if (name, dependency) in EXCEPTIONS:
                used.add((name, dependency))
            else:
                errors.append(f"{name} -> {dependency}: {broken}")
    for name, dependency in sorted(set(EXCEPTIONS) - used):
        errors.append(f"{name} -> {dependency}: listed as an exception, but not needed")
    if errors:
        print("The layers are broken (docs/architecture.md, Crate Structure):")
        for e in errors:
            print(f"  {e}")
        print("Take what the crate needs through a hook or a trait, or move the code to the layer")
        print("that owns it. A new exception goes into EXCEPTIONS in tools/check_layers.py.")
        return 1
    print(f"layers OK: {len(layers)} crates, {checked} dependencies, {len(EXCEPTIONS)} exceptions")
    return 0


if __name__ == "__main__":
    sys.exit(main())
