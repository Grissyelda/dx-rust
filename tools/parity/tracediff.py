#!/usr/bin/env python3
"""Parity step 4: compares two traces in the DXTRACE format (the original's, from the DXTrace mod, and ours).

    python3 tools/parity/tracediff.py <original.log> <ours.log> [--pos 8] [--vel 40] [--report out.md]

Samples are matched by time (ours interpolated to the original's sample times). For the player and every pawn the
two runs share, it reports the largest position / velocity gap, when it first went over the tolerance, and the
physics / state at that moment; bool flags set in one run and not the other; and how far the runs' movers went.
Exit status 1 when anything is over tolerance. Traces quote the original's names and positions: keep them under
parity_private/.
"""
import argparse
import bisect
import math
import sys


def load(path):
    """{key: [(t, fields)]}, flags {name: (t, value)}, meta"""
    rows = {}
    flags = {}
    meta = {}
    for line in open(path, encoding="latin-1"):
        p = line.split()
        if len(p) < 2:
            continue
        try:
            t = float(p[0])
        except ValueError:
            continue
        k = p[1]
        if k == "B":
            meta["scenario"], meta["map"] = (p[2:4] + ["?", "?"])[:2]
        elif k == "E":
            meta["end"] = t
        elif k == "P":
            rows.setdefault("player", []).append((t, p[2:]))
        elif k == "N" and len(p) >= 3:
            rows.setdefault("pawn " + p[2], []).append((t, p[3:]))
        elif k == "M" and len(p) >= 3:
            rows.setdefault("mover " + p[2], []).append((t, p[3:]))
        elif k == "F" and len(p) >= 4:
            flags.setdefault(p[2].lower(), (t, p[3]))
    return rows, flags, meta


def vec(f, i):
    try:
        return (float(f[i]), float(f[i + 1]), float(f[i + 2]))
    except (ValueError, IndexError):
        return None


def lerp(a, b, u):
    return tuple(x + (y - x) * u for x, y in zip(a, b))


def at(series, t, i):
    """Vector i..i+2 of a series at time t (linear between samples), or None outside it."""
    ts = [s[0] for s in series]
    j = bisect.bisect_left(ts, t)
    if j < len(ts) and abs(ts[j] - t) < 1e-6:
        return vec(series[j][1], i)
    if j == 0 or j >= len(ts):
        return None
    a, b = vec(series[j - 1][1], i), vec(series[j][1], i)
    if a is None or b is None:
        return None
    u = (t - ts[j - 1]) / (ts[j] - ts[j - 1])
    return lerp(a, b, u)


def nearest(series, t):
    ts = [s[0] for s in series]
    j = min(range(len(ts)), key=lambda k: abs(ts[k] - t))
    return series[j][1]


def dist(a, b):
    return math.sqrt(sum((x - y) ** 2 for x, y in zip(a, b)))


def compare(orig, ours, key, pos_tol, vel_tol):
    """(worst pos, worst vel, first time over, detail at that time)"""
    o, u = orig[key], ours[key]
    worst_p = worst_v = 0.0
    first = None
    for t, f in o:
        if key.startswith("mover"):
            pa, pb = vec(f, 0), at(u, t, 0)
            va = vb = None
        else:
            pa, pb = vec(f, 0), at(u, t, 0)
            va, vb = vec(f, 3), at(u, t, 3)
        if pa is None or pb is None:
            continue
        dp = dist(pa, pb)
        dv = dist(va, vb) if va and vb else 0.0
        worst_p = max(worst_p, dp)
        worst_v = max(worst_v, dv)
        if first is None and (dp > pos_tol or dv > vel_tol):
            mine = nearest(u, t)
            first = (t, dp, dv, f, mine)
    return worst_p, worst_v, first


def best_shift(orig, ours, span=0.5, step=0.01, key="player"):
    """The time shift for our trace (within +-span) that makes one track's path (the player's by default) closest to
    the original's."""
    if key not in orig or key not in ours:
        return 0.0
    o = orig[key]
    best, best_err = 0.0, None
    n = int(span / step)
    for k in range(-n, n + 1):
        d = k * step
        u = [(t + d, f) for t, f in ours[key]]
        err, cnt = 0.0, 0
        for t, f in o:
            pa, pb = vec(f, 0), at(u, t, 0)
            if pa and pb:
                err += dist(pa, pb)
                cnt += 1
        if cnt and (best_err is None or err / cnt < best_err - 1e-9):
            best, best_err = d, err / cnt
    return best


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("original")
    ap.add_argument("ours")
    ap.add_argument("--pos", type=float, default=8.0, help="position tolerance, units")
    ap.add_argument("--vel", type=float, default=40.0, help="velocity tolerance, units/s")
    ap.add_argument("--report")
    ap.add_argument("--no-align", action="store_true", help="don't shift our times to line up the player's path")
    ap.add_argument("--pawn-span", type=float, default=2.0,
                    help="each NPC is also lined up on its own within this many seconds (a pawn waits a random 0.2 to "
                         "1.2 s before it first follows its orders, so the two games' pawns set off at different "
                         "moments, and the two clocks start from different events: the original 1 s into the level, counting "
                         "its slow first frame, ours 1 s after the loading screen); 0 turns it off")
    a = ap.parse_args()
    orig, oflags, ometa = load(a.original)
    ours, uflags, umeta = load(a.ours)
    shift = 0.0 if a.no_align else best_shift(orig, ours)
    if shift:
        ours = {k: [(t + shift, f) for t, f in v] for k, v in ours.items()}
    out = []
    out.append(f"# Trace diff: {ometa.get('scenario', '?')} on {ometa.get('map', '?')}\n")
    out.append(f"Tolerances: position {a.pos} units, velocity {a.vel} units/s. Original ends at "
               f"{ometa.get('end', '?')} s, ours at {umeta.get('end', '?')} s. Our times shifted by {shift:+.2f} s "
               f"to line up the player's path (input lands on frames, so the two runs start a frame or so apart).\n")
    bad = 0
    out.append("| What | Worst position gap | Worst velocity gap | First over tolerance | Original then | Ours then |")
    out.append("|---|---|---|---|---|---|")
    keys = sorted(set(orig) & set(ours), key=lambda k: (k != "player", k))
    for k in keys:
        name = k
        if k.startswith("pawn") and a.pawn_span > 0:
            d = best_shift(orig, ours, span=a.pawn_span, step=0.02, key=k)
            if d:
                ours = dict(ours)
                ours[k] = [(t + d, f) for t, f in ours[k]]
                name = f"{k} ({d:+.2f} s)"
        wp, wv, first = compare(orig, ours, k, a.pos, a.vel)
        if first:
            bad += 1
            t, dp, dv, f, mine = first
            out.append(f"| {name} | {wp:.1f} | {wv:.1f} | {t:.2f} s ({dp:.1f} / {dv:.1f}) | {' '.join(f[:9])} | {' '.join(mine[:9])} |")
        else:
            out.append(f"| {name} | {wp:.1f} | {wv:.1f} | - | | |")
    only_o = sorted(k for k in orig if k not in ours and not k.startswith("mover"))
    only_u = sorted(k for k in ours if k not in orig and not k.startswith("mover"))
    if only_o:
        out.append(f"\nOnly in the original's trace: {', '.join(only_o)}")
    if only_u:
        out.append(f"\nOnly in ours: {', '.join(only_u)}")
    mo = sorted(k for k in orig if k.startswith("mover") and k not in ours)
    mu = sorted(k for k in ours if k.startswith("mover") and k not in orig)
    if mo:
        bad += len(mo)
        out.append(f"\nMovers that moved only in the original: {', '.join(m[6:] for m in mo)}")
    if mu:
        bad += len(mu)
        out.append(f"\nMovers that moved only in ours: {', '.join(m[6:] for m in mu)}")
    fl = []
    for n in sorted(set(oflags) | set(uflags)):
        o, u = oflags.get(n), uflags.get(n)
        if (o and o[1]) != (u and u[1]):
            fl.append(f"{n}: original {o[1] if o else '-'} at {o[0] if o else '-'}, ours {u[1] if u else '-'} at {u[0] if u else '-'}")
    if fl:
        bad += len(fl)
        out.append("\nFlags that differ:\n" + "\n".join("- " + x for x in fl))
    text = "\n".join(out) + "\n"
    if a.report:
        open(a.report, "w").write(text)
    print(text)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
