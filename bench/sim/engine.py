"""Discrete-event engine: threads (generators yielding cpu work or waits) on cores of given
speeds, FIFO among runnable threads or by priority, with a wake-up latency for sleeping waiters
and a spin window for progress waiters. Does not depend on the machine it runs on."""
import collections, heapq, itertools


class Event:
    def __init__(s):
        s.set_, s.waiters = False, []


class Progress:
    def __init__(s):
        s.v, s.waiters = 0, []


class Engine:
    def __init__(s, speeds, wake=15.0, spin=60.0, quantum=2000.0, policy="fifo"):
        s.speeds = sorted(speeds, reverse=True)
        s.core = [None] * len(speeds)
        s.now, s.heap, s.seq = 0.0, [], itertools.count()
        s.ready = []
        s.wake, s.spin, s.quantum, s.policy = wake, spin, quantum, policy
        s.busy = 0.0
        s.spun = 0.0

    def at(s, t, fn):
        heapq.heappush(s.heap, (t, next(s.seq), fn))

    def spawn(s, gen, prio=0, delay=0.0):
        th = {"gen": gen, "prio": prio, "core": None, "since": 0.0, "epoch": 0}
        s.at(s.now + delay, lambda: s.make_ready(th))
        return th

    def make_ready(s, th):
        key = (th["prio"], next(s.seq)) if s.policy == "prio" else (0, next(s.seq))
        heapq.heappush(s.ready, (key, id(th), th))
        s.dispatch()

    def dispatch(s):
        while s.ready:
            idle = [i for i, t in enumerate(s.core) if t is None]
            if not idle:
                return
            _, _, th = heapq.heappop(s.ready)
            c = idle[0]
            s.core[c], th["core"], th["since"] = th, c, s.now
            s.step(th)

    def release(s, th):
        s.core[th["core"]] = None
        th["core"] = None

    def step(s, th):
        """Runs `th` (which holds a core) until it starts cpu work, blocks or ends."""
        while True:
            try:
                y = next(th["gen"])
            except StopIteration:
                s.release(th)
                s.at(s.now, s.dispatch)
                return
            if y[0] == "cpu":
                if y[1] <= 0:
                    continue
                # a faster idle core, if any (cheap migration at a unit boundary)
                idle = [i for i, t in enumerate(s.core) if t is None]
                if idle and s.speeds[idle[0]] > s.speeds[th["core"]]:
                    s.core[th["core"]] = None
                    th["core"] = idle[0]
                    s.core[idle[0]] = th
                dt = y[1] / s.speeds[th["core"]]
                s.busy += dt
                s.at(s.now + dt, lambda: s.cpu_done(th))
                return
            if y[0] == "wait":
                ev = y[1]
                if ev.set_:
                    continue
                ev.waiters.append(th)
                s.release(th)
                s.at(s.now, s.dispatch)
                return
            if y[0] == "waitp":
                p, need = y[1], y[2]
                if p.v >= need:
                    continue
                th["epoch"] += 1
                ep = th["epoch"]
                th["spin0"] = s.now
                p.waiters.append((need, th, ep))
                s.at(s.now + s.spin, lambda: s.spin_out(th, ep))
                return

    def cpu_done(s, th):
        if s.ready and s.now - th["since"] >= s.quantum:
            s.release(th)
            s.make_ready(th)
            return
        s.step(th)

    def spin_out(s, th, ep):
        if th["epoch"] != ep or th.get("spinning_done") == ep:
            return
        th["asleep"] = ep
        s.busy += s.spin
        s.spun += s.spin
        s.release(th)
        s.dispatch()

    def set(s, ev):
        ev.set_ = True
        for th in ev.waiters:
            s.at(s.now + s.wake, lambda th=th: s.make_ready(th))
        ev.waiters = []

    def publish(s, p, v):
        p.v = max(p.v, v)
        keep = []
        for need, th, ep in p.waiters:
            if p.v < need:
                keep.append((need, th, ep))
            elif th.get("asleep") == ep:
                s.at(s.now + s.wake, lambda th=th: s.make_ready(th))
            else:  # still spinning: goes on at once on its core
                th["spinning_done"] = ep
                d = s.now - th["spin0"]
                s.busy += d
                s.spun += d
                s.at(s.now, lambda th=th: s.step(th))
        p.waiters = keep

    def run(s):
        while s.heap:
            t, _, fn = heapq.heappop(s.heap)
            s.now = t
            fn()
        return s.now


class Pool:
    def __init__(s, eng, slots):
        s.eng, s.slots, s.q, s.used = eng, slots, collections.deque(), 0

    def submit(s, mk, prio=0):
        s.q.append((mk, prio))
        s.pump()

    def pump(s, delay=None):
        while s.q and s.used < s.slots:
            mk, prio = s.q.popleft()
            s.used += 1
            s.eng.spawn(s.wrap(mk()), prio, delay=s.eng.wake if delay is None else delay)

    def wrap(s, gen):
        yield from gen
        s.used -= 1
        s.pump(0.0)
