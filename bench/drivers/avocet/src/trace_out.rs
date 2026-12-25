//! `AVOCET_TRACE=<file.tsv>`: the row trace (design 23a.2), one line per sample: index,
//! row (empty for whole-picture stages), stage, thread-CPU nanoseconds. Needs the `trace`
//! feature (`cargo build --release --features trace`); one thread only.

#[cfg(feature = "trace")]
pub fn write_trace(flush: &avocet::Flush) {
    let Ok(path) = std::env::var("AVOCET_TRACE") else {
        return;
    };
    let mut tsv = String::from("index\trow\tstage\tcpu_ns\n");
    for s in flush.row_trace() {
        let row = s.row.map_or(String::new(), |r| r.to_string());
        tsv += &format!("{}\t{row}\t{}\t{}\n", s.index, s.stage.name(), s.cpu_ns);
    }
    std::fs::write(&path, tsv).unwrap_or_else(|e| crate::fail(&format!("{path}: {e}")));
}

#[cfg(not(feature = "trace"))]
pub fn write_trace(_: &avocet::Flush) {
    if std::env::var_os("AVOCET_TRACE").is_some() {
        crate::fail("AVOCET_TRACE needs a driver built with --features trace");
    }
}
