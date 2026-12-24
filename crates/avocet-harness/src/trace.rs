//! FFmpeg's `trace_headers` log (`-v trace -bsf:v trace_headers`) as data: every syntax
//! element it prints, as (name, value), in stream order. A black-box parser's reading of
//! the stream, used to check header fields.

/// Parses the log; lines that are not syntax elements are skipped.
pub fn parse(log: &str) -> Vec<(String, i64)> {
    log.lines()
        .filter_map(|l| l.split_once("[trace_headers @ ").map(|(_, r)| r))
        .filter_map(|r| r.split_once("] ").map(|(_, r)| r))
        .filter_map(|r| {
            let (lhs, value) = r.rsplit_once(" = ")?;
            let name = lhs.split_whitespace().nth(1)?;
            Some((name.to_string(), value.trim().parse().ok()?))
        })
        .collect()
}

/// Every value of the syntax element `name`.
pub fn field(trace: &[(String, i64)], name: &str) -> Vec<i64> {
    trace.iter().filter(|(n, _)| n == name).map(|(_, v)| *v).collect()
}

/// The first value of `name`; panics when the element is absent.
pub fn first(trace: &[(String, i64)], name: &str) -> i64 {
    *field(trace, name)
        .first()
        .unwrap_or_else(|| panic!("{name} absent from the stream"))
}
