"""Optional VRAM readings for MIG parents whose normal GPU query is unavailable.

A100 MIG utilization is unsupported, and an unprivileged container may read
its assigned instances' memory while the physical parent's memory is denied.
Only observational NVML calls are used; there is no CUDA or pip dependency.
"""

import ctypes as C
import signal


class Memory(C.Structure):
    _fields_ = [("total", C.c_ulonglong), ("free", C.c_ulonglong), ("used", C.c_ulonglong)]


class Utilization(C.Structure):
    _fields_ = [("gpu", C.c_uint), ("memory", C.c_uint)]


def bind(lib, name, args):
    function = getattr(lib, name)
    function.restype = C.c_int
    function.argtypes = args
    return function


def sample(lib):
    initialize = bind(lib, "nvmlInit_v2", [])
    shutdown = bind(lib, "nvmlShutdown", [])
    count = bind(lib, "nvmlDeviceGetCount_v2", [C.POINTER(C.c_uint)])
    parent_at = bind(lib, "nvmlDeviceGetHandleByIndex_v2", [C.c_uint, C.POINTER(C.c_void_p)])
    memory = bind(lib, "nvmlDeviceGetMemoryInfo", [C.c_void_p, C.POINTER(Memory)])
    utilization = bind(lib, "nvmlDeviceGetUtilizationRates", [C.c_void_p, C.POINTER(Utilization)])
    mig_mode = bind(lib, "nvmlDeviceGetMigMode", [C.c_void_p, C.POINTER(C.c_uint), C.POINTER(C.c_uint)])
    mig_count = bind(lib, "nvmlDeviceGetMaxMigDeviceCount", [C.c_void_p, C.POINTER(C.c_uint)])
    child_at = bind(lib, "nvmlDeviceGetMigDeviceHandleByIndex", [C.c_void_p, C.c_uint, C.POINTER(C.c_void_p)])
    instance_id = bind(lib, "nvmlDeviceGetGpuInstanceId", [C.c_void_p, C.POINTER(C.c_uint)])
    if initialize() != 0:
        return []
    rows = []
    try:
        devices = C.c_uint()
        if count(C.byref(devices)) != 0:
            return rows
        for index in range(min(devices.value, 64)):
            parent = C.c_void_p()
            if parent_at(index, C.byref(parent)) != 0:
                continue
            parent_memory, busy = Memory(), Utilization()
            readable_memory = memory(parent, C.byref(parent_memory)) == 0 and parent_memory.total > 0
            readable_busy = utilization(parent, C.byref(busy)) == 0 and busy.gpu <= 100
            # The original nvidia-smi row already counts a partially readable
            # parent. Appending slices for it would count the same GPU twice.
            if readable_memory or readable_busy:
                continue
            current, pending, children = C.c_uint(), C.c_uint(), C.c_uint()
            if mig_mode(parent, C.byref(current), C.byref(pending)) != 0 or current.value != 1:
                continue
            if mig_count(parent, C.byref(children)) != 0:
                continue
            seen, used, total = set(), 0, 0
            for child_index in range(min(children.value, 128)):
                child, instance = C.c_void_p(), C.c_uint()
                if child_at(parent, child_index, C.byref(child)) != 0:
                    continue
                if instance_id(child, C.byref(instance)) != 0 or instance.value in seen:
                    continue
                reading = Memory()
                if memory(child, C.byref(reading)) != 0 or reading.total == 0:
                    continue
                # Compute instances can share one GPU instance's memory.
                # Deduplication is per physical parent; GI IDs can repeat.
                seen.add(instance.value)
                used += min(reading.used, reading.total)
                total += reading.total
            if total > 0:
                # One row per physical parent keeps the card count honest.
                # Unknown utilization stays unknown, rather than becoming 0%.
                rows.append("gpu-nvidia [N/A], %d, %d" % (used // (1 << 20), total // (1 << 20)))
        return rows
    finally:
        shutdown()


def main():
    # The default signal action interrupts even a blocked ctypes driver call.
    # Keep it armed through shutdown, and print only a complete probe result.
    signal.signal(signal.SIGALRM, signal.SIG_DFL)
    signal.alarm(2)
    try:
        rows = sample(C.CDLL("libnvidia-ml.so.1"))
        for row in rows:
            print(row)
    except (AttributeError, OSError, ValueError):
        pass
    finally:
        signal.alarm(0)


if __name__ == "__main__":
    main()
