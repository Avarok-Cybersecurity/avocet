//! The (m, n) pairs of every context variable (Tables 9-12 to 9-33, from
//! `data/cabac_init_9_*.tsv`), indexed `INIT[ctxIdx][set]` with set 0 for I slices and sets
//! 1..=3 for cabac_init_idc 0..=2. `None` where the standard gives no value: ctxIdx 276
//! (end_of_slice_flag, 9.3.1.1 NOTE 2) and the P/B-only contexts in the I set.

use crate::tsv::Cursor;

/// Context variables of 9.3.1.1: ctxIdx 0..=1023.
pub const NUM_CTX: usize = 1024;

/// ctxIdx of end_of_slice_flag and of the I_PCM bin of mb_type (decoded by DecodeTerminate).
pub const CTX_TERMINATE: usize = 276;

pub type InitValue = Option<(i8, i8)>;

const FILES: [&[u8]; 22] = [
    include_bytes!("../../../data/cabac_init_9_12.tsv"),
    include_bytes!("../../../data/cabac_init_9_13.tsv"),
    include_bytes!("../../../data/cabac_init_9_14.tsv"),
    include_bytes!("../../../data/cabac_init_9_15.tsv"),
    include_bytes!("../../../data/cabac_init_9_16.tsv"),
    include_bytes!("../../../data/cabac_init_9_17.tsv"),
    include_bytes!("../../../data/cabac_init_9_18.tsv"),
    include_bytes!("../../../data/cabac_init_9_19.tsv"),
    include_bytes!("../../../data/cabac_init_9_20.tsv"),
    include_bytes!("../../../data/cabac_init_9_21.tsv"),
    include_bytes!("../../../data/cabac_init_9_22.tsv"),
    include_bytes!("../../../data/cabac_init_9_23.tsv"),
    include_bytes!("../../../data/cabac_init_9_24.tsv"),
    include_bytes!("../../../data/cabac_init_9_25.tsv"),
    include_bytes!("../../../data/cabac_init_9_26.tsv"),
    include_bytes!("../../../data/cabac_init_9_27.tsv"),
    include_bytes!("../../../data/cabac_init_9_28.tsv"),
    include_bytes!("../../../data/cabac_init_9_29.tsv"),
    include_bytes!("../../../data/cabac_init_9_30.tsv"),
    include_bytes!("../../../data/cabac_init_9_31.tsv"),
    include_bytes!("../../../data/cabac_init_9_32.tsv"),
    include_bytes!("../../../data/cabac_init_9_33.tsv"),
];

pub const INIT: [[InitValue; 4]; NUM_CTX] = parse();

const fn parse() -> [[InitValue; 4]; NUM_CTX] {
    let mut t = [[None; 4]; NUM_CTX];
    let mut seen = [false; NUM_CTX];
    let mut f = 0;
    while f < FILES.len() {
        let mut c = Cursor::new(FILES[f]);
        while c.next_row() {
            let ctx = c.int() as usize;
            assert!(
                ctx < NUM_CTX && !seen[ctx],
                "cabac_init: ctxIdx out of range or repeated"
            );
            seen[ctx] = true;
            let mut set = 0;
            while set < 4 {
                t[ctx][set] = match (c.opt_signed(), c.opt_signed()) {
                    (Some(m), Some(n)) => Some((m as i8, n as i8)),
                    (None, None) => None,
                    _ => panic!("cabac_init: m without n"),
                };
                set += 1;
            }
            c.row_done();
        }
        f += 1;
    }
    let mut ctx = 0;
    while ctx < NUM_CTX {
        assert!(seen[ctx] == (ctx != CTX_TERMINATE), "cabac_init: a ctxIdx is missing");
        ctx += 1;
    }
    t
}
