#!/usr/bin/env python3
"""Run the actual MIG probe with deterministic NVML answers and its shell wrapper.

This stdlib-only check uses fake NVML and NVIDIA tool replies, with no daemon.
Pass --print-command to print the compiled production Linux GPU command for
an explicitly authorized read-only host probe.
"""

import contextlib
import ctypes as C
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
GPU = ROOT / "crates/sheprd-gpui/src/system_load/gpu.rs"
HELPER = GPU.with_name("gpu_mig.py")
spec = importlib.util.spec_from_file_location("gpu_mig", HELPER)
probe = importlib.util.module_from_spec(spec)
spec.loader.exec_module(probe)
MIB = 1 << 20


class Function:
    def __init__(self, fn):
        self.fn = fn

    def __call__(self, *args):
        return self.fn(*args)


def set_uint(pointer, value):
    C.cast(pointer, C.POINTER(C.c_uint)).contents.value = value


class Nvml:
    """C-level responses only: all enumeration/aggregation logic is the real probe."""

    def __init__(self, parents, initialize=0):
        self.parents = parents
        self.devices = {i + 1: parent for i, parent in enumerate(parents)}
        self.children = {}
        self.parent_queries = self.child_queries = self.shutdown_calls = 0
        for index, parent in enumerate(parents):
            for child_index, child in enumerate(parent.get("children", [])):
                self.children[1000 + index * 128 + child_index] = child
        self.nvmlInit_v2 = Function(lambda: initialize)
        self.nvmlShutdown = Function(self.shutdown)
        self.nvmlDeviceGetCount_v2 = Function(lambda out: set_uint(out, len(parents)) or 0)
        self.nvmlDeviceGetHandleByIndex_v2 = Function(self.parent_at)
        self.nvmlDeviceGetMemoryInfo = Function(self.memory)
        self.nvmlDeviceGetUtilizationRates = Function(self.utilization)
        self.nvmlDeviceGetMigMode = Function(self.mode)
        self.nvmlDeviceGetMaxMigDeviceCount = Function(self.child_count)
        self.nvmlDeviceGetMigDeviceHandleByIndex = Function(self.child_at)
        self.nvmlDeviceGetGpuInstanceId = Function(self.instance)

    def shutdown(self):
        self.shutdown_calls += 1
        return 0

    def parent_at(self, index, out):
        self.parent_queries += 1
        if self.parents[index].get("denied"):
            return 4
        C.cast(out, C.POINTER(C.c_void_p)).contents.value = index + 1
        return 0

    def memory(self, handle, out):
        data = self.devices.get(handle.value, self.children.get(handle.value))
        if data.get("memory") is None:
            return 4
        used, total = data["memory"]
        memory = C.cast(out, C.POINTER(probe.Memory)).contents
        memory.total, memory.used, memory.free = total * MIB, used * MIB, (total - used) * MIB
        return 0

    def utilization(self, handle, out):
        value = self.devices[handle.value].get("busy")
        if value is None:
            return 3
        C.cast(out, C.POINTER(probe.Utilization)).contents.gpu = value
        return 0

    def mode(self, handle, current, pending):
        set_uint(current, int(self.devices[handle.value].get("mig", False)))
        return 0

    def child_count(self, handle, out):
        set_uint(out, self.devices[handle.value].get("declared_children", len(self.devices[handle.value].get("children", []))))
        return 0

    def child_at(self, handle, index, out):
        self.child_queries += 1
        key = 1000 + (handle.value - 1) * 128 + index
        if key not in self.children or self.children[key].get("denied"):
            return 4
        C.cast(out, C.POINTER(C.c_void_p)).contents.value = key
        return 0

    def instance(self, handle, out):
        child = self.children[handle.value]
        if child.get("gi") is None:
            return 4
        set_uint(out, child["gi"])
        return 0


def checks():
    child = {"gi": 0, "memory": (2048, 4096)}
    parent = {"mig": True, "children": [child]}
    cases = [
        ("normal", [{"memory": (1024, 8192), "busy": 20}], []),
        ("non-MIG", [{}], []),
        ("parent-busy-only", [dict(parent, busy=0)], []),
        ("parent-memory-only", [dict(parent, memory=(2048, 4096))], []),
        ("restricted-parent", [dict(parent, denied=True)], []),
        ("restricted-child", [{"mig": True, "children": [{"gi": 0}]}], []),
        ("single-MIG", [parent], ["gpu-nvidia [N/A], 2048, 4096"]),
        ("duplicate-CI", [{"mig": True, "children": [child, child]}], ["gpu-nvidia [N/A], 2048, 4096"]),
        ("distinct-GI", [{"mig": True, "children": [child, {"gi": 1, "memory": (1024, 4096)}]}], ["gpu-nvidia [N/A], 3072, 8192"]),
        ("distinct-parents", [parent, parent], ["gpu-nvidia [N/A], 2048, 4096"] * 2),
        ("later-readable-CI", [{"mig": True, "children": [{"gi": 0}, child]}], ["gpu-nvidia [N/A], 2048, 4096"]),
    ]
    for name, parents, expected in cases:
        lib = Nvml(parents)
        assert probe.sample(lib) == expected, name
        assert lib.shutdown_calls == 1, name
    lib = Nvml([parent], initialize=4)
    assert probe.sample(lib) == [] and lib.shutdown_calls == 0
    lib = Nvml([dict(parent, declared_children=100000)])
    assert probe.sample(lib) == ["gpu-nvidia [N/A], 2048, 4096"] and lib.child_queries == 128
    loader = probe.C.CDLL
    try:
        def unavailable(_):
            raise OSError("no NVML")
        probe.C.CDLL = unavailable
        with contextlib.redirect_stdout(io.StringIO()) as output:
            probe.main()
        assert output.getvalue() == ""
    finally:
        probe.C.CDLL = loader
    return len(cases) + 3


def command(directory):
    source = GPU.read_text()
    constant = re.search(r"pub\(super\) const LINUX_COMMAND: &str = .*?;\n(?=\n///)", source, re.S).group()
    constant = constant.replace('include_str!("gpu_mig.py")', 'include_str!(r"%s")' % HELPER)
    rust = directory / "command.rs"
    rust.write_text('mod gpu {\n' + constant + '\n}\nfn main() { print!("{}", gpu::LINUX_COMMAND); }\n')
    binary = directory / "command"
    rustc = os.environ.get("RUSTC") or shutil.which("rustc") or str(Path.home() / ".cargo/bin/rustc")
    subprocess.run([rustc, "--edition=2024", str(rust), "-o", str(binary)], check=True, timeout=10)
    result = subprocess.check_output([str(binary)], text=True, timeout=3)
    subprocess.run(["/bin/sh", "-n"], input=result, text=True, check=True, timeout=3)
    return result


def shell_checks(directory, script):
    bin_dir = directory / "bin"
    bin_dir.mkdir()
    for name in ["cat", "sed", "timeout"]:
        (bin_dir / name).symlink_to("/usr/bin/" + name)
    smi = bin_dir / "nvidia-smi"
    smi.write_text("#!/bin/sh\nprintf '20, 512, 4096\\n'\n")
    smi.chmod(0o700)
    python = bin_dir / "python3"
    marker = directory / "python-called"
    python.write_text("#!/bin/sh\n: > %s\nexit 97\n" % shlex.quote(str(marker)))
    python.chmod(0o700)
    env = {"PATH": str(bin_dir)}
    result = subprocess.run(["/bin/sh", "-s"], input=script, text=True, capture_output=True, env=env, timeout=5)
    assert result.returncode == 0 and "gpu-nvidia 20, 512, 4096" in result.stdout
    assert not marker.exists(), "normal numeric readings must not start Python"
    smi.write_text("#!/bin/sh\nprintf '[N/A], [Insufficient Permissions], [Insufficient Permissions]\\n'\n")
    result = subprocess.run(["/bin/sh", "-s"], input=script, text=True, capture_output=True, env=env, timeout=5)
    assert result.returncode == 0 and "gpu-nvidia [N/A]" in result.stdout
    assert marker.exists(), "restricted readings must attempt the optional fallback"
    python.unlink()
    result = subprocess.run(["/bin/sh", "-s"], input=script, text=True, capture_output=True, env=env, timeout=5)
    assert result.returncode == 0 and "gpu-nvidia [N/A]" in result.stdout


def timeout_checks():
    # Exercise main's real hard timeout, including a stuck shutdown. No driver
    # is loaded: only the C-call responses are replaced in these child processes.
    for blocked in ["nvmlInit_v2", "nvmlShutdown"]:
        child = '''
import importlib.util,sys,time
sys.dont_write_bytecode=True
spec=importlib.util.spec_from_file_location("probe",sys.argv[1])
probe=importlib.util.module_from_spec(spec);spec.loader.exec_module(probe)
class Function:
    def __init__(self,name):self.name=name
    def __call__(self,*args):
        if self.name==sys.argv[2]:time.sleep(60)
        return 0
class Library:
    def __getattr__(self,name):return Function(name)
probe.C.CDLL=lambda _:Library()
probe.main()
'''
        started = time.monotonic()
        result = subprocess.run([sys.executable, "-I", "-c", child, str(HELPER), blocked], capture_output=True, timeout=6)
        assert result.returncode == -signal.SIGALRM and time.monotonic() - started < 5


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="gpu-mig-check-") as td:
        directory = Path(td)
        script = command(directory)
        if sys.argv[1:] == ["--print-command"]:
            print(script, end="")
        else:
            count = checks()
            shell_checks(directory, script)
            timeout_checks()
            print(json.dumps({"actual_helper_cases_passed": count + 2, "compiled_production_shell_checks_passed": 3}))
