"""The jobs one picture is made of, as generators for the engine: today's analyser and finisher
pair, a whole B picture, and the design's row tasks (merged rows, wavefront, entropy job)."""
from engine import Event, Progress


def make_jobs(eng, pool, o, rows, st, cpu):
    need = lambda r: min(r + o["reach_rows"], rows)

    def analyser(t, row_ready):
        c = t["c"]
        if o["alloc"] == "worker" and t.get("alloc"):
            yield cpu(t["alloc"] / st)
        for r in range(rows):
            for ref in t["l0"]:
                yield ("waitp", ref["prog"], need(r))
            yield cpu(c["a_row"][r] + o["hand"] * c["a_hand"][r])
            eng.set(row_ready[r])

    def publish_rows(t, k):
        eng.publish(t["prog"], k)

    def finisher(t, row_ready, ent_ready):
        c = t["c"]
        for r in range(rows):
            yield ("wait", row_ready[r])
            yield cpu(o["hand"] * c["f_put"][r] + c["f_deblock"][r] + c["f_publish"][r])
            k = max(r - 1, 0) if o["deblock"] else r
            publish_rows(t, k)
            if o["entropy"] == "finisher":
                yield cpu(c["f_entropy"][r])
            else:
                eng.set(ent_ready[r])
        yield cpu(c["f_deblock"][rows] + c["f_finish"])
        publish_rows(t, rows)
        eng.set(t["complete"])
        for fn in t["then"]:
            fn()
        t["then"] = None
        if o["entropy"] == "finisher":
            yield cpu(c["f_assemble"])
            eng.set(t["done"])

    def entropy_job(t, ent_ready):
        c = t["c"]
        for r in range(rows):
            yield ("wait", ent_ready[r])
            yield cpu(c["f_entropy"][r])
        yield ("wait", t["complete"])
        yield cpu(c["f_assemble"])
        eng.set(t["done"])

    # wavefront / merged pictures: one job per row in flight, rows in `seg` segments
    def wf_picture(t, width):
        c, S = t["c"], o["seg"]
        segdone = [Progress() for _ in range(rows)]
        ent_ready = [Event() for _ in range(rows)]
        nxt = [0]
        pub = [0]
        rowfin = [False] * rows

        def worker():
            if o["alloc"] == "worker" and t.get("alloc"):
                a, t["alloc"] = t["alloc"], 0
                yield cpu(a / st)
            while nxt[0] < rows:
                r = nxt[0]
                nxt[0] += 1
                for ref in t["l0"] + (t["l1"] if o["b_mode"] == "rows" else []):
                    yield ("waitp", ref["prog"], need(r))
                if t["kind"] == "B":
                    per = c["b"] * o.get("b_analysis", 0.8) / rows
                    ent = c["b"] * (1 - o.get("b_analysis", 0.8)) / rows
                    extra = 0.0
                else:
                    per = c["a_row"][r] + o["hand"] * (c["a_hand"][r] + c["f_put"][r])
                    extra = c["f_deblock"][r] + c["f_publish"][r] * o.get("pub_scale", 0.7)
                for j in range(S):
                    if r > 0:
                        yield ("waitp", segdone[r - 1], j + 1)
                    yield cpu(per / S + o.get("wf_sync", 1.0))
                    eng.publish(segdone[r], j + 1)
                if extra:
                    yield cpu(extra)
                rowfin[r] = True
                while pub[0] < rows and rowfin[pub[0]]:
                    pub[0] += 1
                # row k's half-sample band needs row k + 1 in place: publish one behind
                k = pub[0] - (2 if o["deblock"] else 1)
                if t["kind"] != "B" and k > 0:
                    publish_rows(t, k)
                eng.set(ent_ready[r])
            if all(rowfin) and not t["complete"].set_:
                if t["kind"] != "B":
                    yield cpu(c["f_finish"])
                    publish_rows(t, rows)
                eng.set(t["complete"])
                for fn in t["then"]:
                    fn()
                t["then"] = None

        def ent():
            for r in range(rows):
                yield ("wait", ent_ready[r])
                if t["kind"] == "B":
                    yield cpu(c["b"] * (1 - o.get("b_analysis", 0.8)) / rows)
                else:
                    yield cpu(c["f_entropy"][r])
            yield ("wait", t["complete"])
            if t["kind"] != "B":
                yield cpu(c["f_assemble"])
            eng.set(t["done"])

        for _ in range(width):
            pool.submit(worker, t["prio"])
        pool.submit(ent, t["prio"])

    def b_whole(t):
        if o["alloc"] == "worker" and t.get("alloc"):
            yield cpu(t["alloc"] / st)
        for _ in range(rows):
            yield cpu(t["c"]["b"] / rows)
        eng.set(t["done"])

    return analyser, finisher, entropy_job, wf_picture, b_whole
