//! Compile-time reader for the TSV tables in `data/`, which `scripts/extract-tables.py`
//! extracts from the standard. Each table therefore exists once, in its TSV; the Rust
//! constants are parsed from it by `const fn`, so a malformed file fails the build.

use crate::bitstream::Code;

pub(crate) struct Cursor<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    pub(crate) const fn new(src: &'a [u8]) -> Self {
        Cursor { src, pos: 0 }
    }

    /// Moves to the start of the next data row, skipping `#` comment lines. False at the end.
    pub(crate) const fn next_row(&mut self) -> bool {
        while self.pos < self.src.len() {
            if self.src[self.pos] == b'#' {
                while self.pos < self.src.len() && self.src[self.pos] != b'\n' {
                    self.pos += 1;
                }
                self.pos += 1;
            } else {
                return true;
            }
        }
        false
    }

    const fn end_cell(&mut self) {
        if self.pos < self.src.len() {
            match self.src[self.pos] {
                b'\t' | b'\n' => self.pos += 1,
                _ => panic!("tsv: cell has trailing characters"),
            }
        }
    }

    const fn dash(&mut self) -> bool {
        if self.pos < self.src.len() && self.src[self.pos] == b'-' {
            self.pos += 1;
            self.end_cell();
            return true;
        }
        false
    }

    /// A non-negative decimal integer; `-` (no entry) is not accepted.
    pub(crate) const fn int(&mut self) -> u32 {
        let mut v: u32 = 0;
        let start = self.pos;
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
            v = v * 10 + (self.src[self.pos] - b'0') as u32;
            self.pos += 1;
        }
        assert!(self.pos > start, "tsv: expected an integer");
        self.end_cell();
        v
    }

    /// An integer or `-`.
    pub(crate) const fn opt_int(&mut self) -> Option<u32> {
        if self.dash() { None } else { Some(self.int()) }
    }

    /// A signed decimal integer such as `-15`, or `-` alone (no entry).
    pub(crate) const fn opt_signed(&mut self) -> Option<i32> {
        let neg = self.pos < self.src.len() && self.src[self.pos] == b'-';
        let alone = neg && (self.pos + 1 == self.src.len() || matches!(self.src[self.pos + 1], b'\t' | b'\n'));
        if alone {
            self.pos += 1;
            self.end_cell();
            return None;
        }
        if neg {
            self.pos += 1;
        }
        let v = self.int() as i32;
        Some(if neg { -v } else { v })
    }

    /// A bit string such as `000101`, or `-`.
    pub(crate) const fn code(&mut self) -> Option<Code> {
        if self.dash() {
            return None;
        }
        let mut code = Code { len: 0, bits: 0 };
        while self.pos < self.src.len() && (self.src[self.pos] == b'0' || self.src[self.pos] == b'1') {
            assert!(code.len < 16, "tsv: code longer than 16 bits");
            code.bits = (code.bits << 1) | (self.src[self.pos] - b'0') as u16;
            code.len += 1;
            self.pos += 1;
        }
        assert!(code.len > 0, "tsv: expected a bit string");
        self.end_cell();
        Some(code)
    }

    /// The raw bytes of a text cell (used for level names such as `1b` or `3.1`).
    pub(crate) const fn word(&mut self) -> (u8, u8, u8) {
        let mut out = [0u8; 3];
        let mut n = 0;
        while self.pos < self.src.len() && self.src[self.pos] != b'\t' && self.src[self.pos] != b'\n' {
            assert!(n < 3, "tsv: word longer than 3 bytes");
            out[n] = self.src[self.pos];
            n += 1;
            self.pos += 1;
        }
        self.end_cell();
        (out[0], out[1], out[2])
    }

    /// Skips a text cell of any length (a row label).
    pub(crate) const fn label(&mut self) {
        while self.pos < self.src.len() && self.src[self.pos] != b'\t' && self.src[self.pos] != b'\n' {
            self.pos += 1;
        }
        self.end_cell();
    }

    /// Asserts that the current row ended.
    pub(crate) const fn row_done(&self) {
        assert!(
            self.pos == 0 || self.src[self.pos - 1] == b'\n',
            "tsv: row has extra cells"
        );
    }
}
