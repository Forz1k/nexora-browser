"""Pure benchmark policies; no Windows or process access at import time."""
import statistics

MIB = 1024**2
GIB = 1024**3

class PressureStop(RuntimeError):
    pass

def reserve_bytes(total, idle_available, low_end=False):
    if not low_end:
        return 3 * GIB
    # Retain at least 768 MiB or 20% of physical RAM; preserve 25% of idle headroom.
    # User observation of continuing paging/latency still overrides this threshold.
    return max(768 * MIB, int(total * 0.20), int(idle_available * 0.25))

def validate_plan(total, counts, low_end=False):
    if not counts or any(n < 0 or n > 100 for n in counts):
        raise ValueError("Tab counts must be between 0 and 100")
    if low_end and (max(counts) > 10 or list(counts) != sorted(counts)):
        raise ValueError("Low-end plan must progress in ascending order, max 10 tabs")
    if total < 6 * GIB and (not low_end or max(counts) > 10):
        raise ValueError("Use the explicit low-end plan on a sub-6 GiB host")

def check_pressure(available, reserve, commit=None, limit=None):
    if available < reserve or (commit is not None and limit and limit - commit < 512 * MIB):
        raise PressureStop("ABORTED_RESOURCE_PRESSURE")

def delta_cpu(first, last, elapsed, logical):
    # A missing/churned process makes a cumulative tree delta non-comparable.
    if elapsed <= 0 or not logical or first["missing"] or last["missing"]:
        return None
    if first["identities"] != last["identities"]:
        return None
    difference = last["cpu"] - first["cpu"]
    return round(100 * difference / elapsed / logical, 4) if difference >= 0 else None

def summary(values):
    values = sorted(x for x in values if x is not None)
    if not values:
        return {"n": 0}
    # Nearest-rank p95 is explicitly a sparse estimate for short trials.
    index = (95 * len(values) + 99) // 100 - 1
    return {"n": len(values), "median": statistics.median(values), "p95_nearest_rank": values[index],
            "min": values[0], "max": values[-1], "p95_sparse": len(values) < 20}
