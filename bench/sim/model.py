"""Trace-driven model of avocet's frame-thread dependency graph: the caller's loop, the pool, each
picture's rows, reference-row waits. simulate() returns speed and busy cores; DEF is today's driver."""
import collections

from engine import Engine, Event, Pool, Progress
from jobs import make_jobs

DEF = dict(
    threads=16, flight=None, slots=None, bframes=1, lookahead=True,
    alloc="caller", a_sto=1330.0, a_ref=2200.0,  # 720p, measured (dispatch trace)
    hand=1.0,            # scale on the hand-over copies (a_hand, f_put)
    reach_rows=5,        # ref rows needed beyond r (64 samples: 5)
    deblock=False,
    entropy="finisher",  # or "own" (a third job; publication never waits for it)
    b_mode="whole",      # "whole": after both refs complete, one job; "rows": row waits, as P
    wf=1, wf_i=1,        # wavefront rows in flight per P picture / per I picture
    merged=False,        # analysis rows publish themselves (no finisher copy stage)
    convert=1.0,         # scale on the caller's per-frame convert
    st=1.0,              # scale on all compute costs (single-thread speed-up)
    seg=8,
)


def simulate(costs, n_frames, speeds, **kw):
    o = dict(DEF, **kw)
    T = o["threads"]
    flight = o["flight"] or T
    eng = Engine(speeds, wake=o.get("wake", 25.0), spin=o.get("spin", 250.0), quantum=o.get("quantum", 2000.0),
                 policy=o.get("policy", "fifo"))
    pool = Pool(eng, o["slots"] or 2 * T)
    rows, g, st = costs["rows"], costs["g"], o["st"]
    P = [f for f in costs["frames"] if f["kind"] == "P"]
    B = [f for f in costs["frames"] if f["kind"] == "B"] or [None]
    I = [f for f in costs["frames"] if f["kind"] == "I"][0]
    cpu = lambda us: ("cpu", us * st)
    cost_ready = [Event() for _ in range(n_frames)]
    lowres_ready = [Event() for _ in range(n_frames)]
    state = {"np": 0, "nb": 0, "spare": 0, "spare_refs": 0, "done_at": {}, "inflight_max": 0}
    tasks = []  # coding order: dicts

    def new_task(kind, display, l0, l1):
        t = {"seq": len(tasks), "kind": kind, "display": display, "l0": l0, "l1": l1, "done": Event(),
             "prog": Progress(), "complete": Event(), "then": []}
        if kind == "I":
            t["c"] = I
        elif kind == "P":
            t["c"] = P[state["np"] % len(P)]
            state["np"] += 1
        else:
            t["c"] = B[state["nb"] % len(B)]
            state["nb"] += 1
        t["prio"] = t["seq"] + (o.get("b_penalty", 4) if kind == "B" else 0)
        tasks.append(t)
        return t

    last_anchor = [None]

    def admit(i, last):
        out = []
        if i == 0:
            out.append(new_task("I", 0, [], []))
            last_anchor[0] = out[0]
        elif o["bframes"] == 0 or B[0] is None:
            t = new_task("P", i, [last_anchor[0]], [])
            last_anchor[0] = t
            out.append(t)
        elif i % 2 == 0 or last:
            prev = last_anchor[0]
            t = new_task("P", i, [prev], [])
            last_anchor[0] = t
            out.append(t)
            if i % 2 == 0:
                out.append(new_task("B", i - 1, [prev], [t]))
        return out

    analyser, finisher, entropy_job, wf_picture, b_whole = make_jobs(eng, pool, o, rows, st, cpu)

    def look(i):
        yield cpu(g["l_lowres"])
        eng.set(lowres_ready[i])
        if i:
            yield ("wait", lowres_ready[i - 1])
        yield cpu(g["l_cost"])
        eng.set(cost_ready[i])

    def dispatch(t):
        a = 0.0
        if state["spare"]:
            state["spare"] -= 1
        else:
            a += o["a_sto"]
        if t["kind"] != "B":
            if state["spare_refs"] >= 2:
                state["spare_refs"] -= 2
            else:
                a += o["a_ref"]
        if o["alloc"] == "caller":
            yield ("cpu", a)
        elif o["alloc"] == "worker":
            t["alloc"] = a
        width = o["wf_i"] if t["kind"] == "I" else o["wf"]
        if t["kind"] == "B":
            if o["b_mode"] == "rows":
                wf_picture(t, o.get("wf_b", 1))
            else:
                later = t["l1"][0]
                go = lambda: pool.submit(lambda: b_whole(t), t["prio"])
                if later["then"] is None:
                    go()
                else:
                    later["then"].append(go)
        elif o["merged"] or width > 1:
            wf_picture(t, width)
        else:
            row_ready = [Event() for _ in range(rows)]
            ent_ready = [Event() for _ in range(rows)]
            pool.submit(lambda: analyser(t, row_ready), t["prio"])
            pool.submit(lambda: finisher(t, row_ready, ent_ready), t["prio"])
            if o["entropy"] == "own":
                pool.submit(lambda: entropy_job(t, ent_ready), t["prio"])

    looking, planned, flying = collections.deque(), collections.deque(), collections.deque()
    out_times = []

    def do_admit(all_):
        while looking:
            i = looking[0]
            if o["lookahead"]:
                if all_ or len(looking) > T:
                    yield ("wait", cost_ready[i])
                elif not cost_ready[i].set_:
                    break
            looking.popleft()
            planned.extend(admit(i, last=False))
            yield ("cpu", g.get("m_admit", 1.0))

    def collect(wait):
        any_ = False
        while flying:
            f = flying[0]
            if wait:
                yield ("wait", f["done"])
            elif not f["done"].set_:
                break
            wait = False
            flying.popleft()
            yield ("cpu", g.get("m_commit_out", 3.0))
            state["spare"] += 1
            if f["kind"] != "B":
                state["spare_refs"] += 2
            out_times.append(eng.now)
            any_ = True
        return any_

    def pump(all_):
        while True:
            yield from do_admit(all_)
            while len(flying) < flight and planned:
                t = planned.popleft()
                yield from dispatch(t)
                flying.append(t)
                state["inflight_max"] = max(state["inflight_max"], len(flying))
            full = len(flying) >= flight or len(planned) > T
            wait = bool(flying) and (all_ or full)
            any_ = yield from collect(wait)
            if not any_ and not wait:
                return
            if all_ and not flying and not planned and not looking:
                return

    def main():
        for i in range(n_frames):
            yield ("cpu", g["m_convert"] * o["convert"])
            if o["lookahead"]:
                pool.submit(lambda i=i: look(i), i - 1)
            looking.append(i)
            yield from pump(False)
        yield from do_admit(True)
        if o["bframes"] and B[0] is not None and (n_frames - 1) % 2 == 1:
            planned.extend(admit(n_frames - 1, last=True))
        yield from pump(True)

    eng.spawn(main(), -10)
    end = eng.run()
    assert len(out_times) == n_frames, (len(out_times), n_frames)
    half = out_times[n_frames // 4: 3 * n_frames // 4]
    steady = (len(half) - 1) / (half[-1] - half[0]) * 1e6 if len(half) > 2 else 0
    return {"fps": n_frames / end * 1e6, "steady_fps": steady, "ms": end / 1e3,
            "util": eng.busy / (end * len(speeds)), "busy_cores": eng.busy / end, "spin_share": eng.spun / max(eng.busy, 1),
            "first_out_ms": out_times[0] / 1e3, "out": [round(t/1e3,1) for t in out_times], "inflight_max": state["inflight_max"]}


M3MAX = [1.0] * 12 + [0.45] * 4
def x86(n): return [1.0] * n
MACHINES = {"m3max": M3MAX, "x86-16c": x86(16), "x86-32c": x86(32), "gh-4vcpu": [1.0, 1.0, 0.3, 0.3], "x86-8c": x86(8), "x86-4c": x86(4), "x86-2c": x86(2), "x86-64c": x86(64)}
