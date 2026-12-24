//! A minimal reader of avocet's Annex B streams for the structure tests: NAL headers and
//! the first fields of an I slice header (7.3.3), after removing emulation prevention.

/// (nal_ref_idc, nal_unit_type, RBSP) of every NAL unit.
pub fn nal_units(stream: &[u8]) -> Vec<(u8, u8, Vec<u8>)> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= stream.len() {
        if stream[i..i + 3] == [0, 0, 1] {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(k, &s)| {
            let mut end = starts.get(k + 1).map_or(stream.len(), |&n| n - 3);
            while end > s && stream[end - 1] == 0 {
                end -= 1; // the next start code's zero_byte
            }
            let (header, body) = (stream[s], &stream[s + 1..end]);
            let mut rbsp = Vec::with_capacity(body.len());
            for (j, &b) in body.iter().enumerate() {
                if !(b == 3 && j >= 2 && body[j - 2] == 0 && body[j - 1] == 0) {
                    rbsp.push(b);
                }
            }
            (header >> 5 & 3, header & 0x1f, rbsp)
        })
        .collect()
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> u32 {
        let b = (self.data[self.pos / 8] >> (7 - self.pos % 8)) & 1;
        self.pos += 1;
        u32::from(b)
    }

    fn u(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |v, _| v << 1 | self.bit())
    }

    fn ue(&mut self) -> u32 {
        let mut zeros = 0;
        while self.bit() == 0 {
            zeros += 1;
        }
        (1 << zeros) - 1 + self.u(zeros)
    }
}

/// The fields of a slice header up to idr_pic_id, for avocet's SPS (frame_num 4 bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliceStart {
    pub first_mb: u32,
    pub slice_type: u32,
    pub frame_num: u32,
    pub idr_pic_id: Option<u32>,
}

pub fn slice_start(nal_type: u8, rbsp: &[u8]) -> SliceStart {
    let mut b = Bits { data: rbsp, pos: 0 };
    let first_mb = b.ue();
    let slice_type = b.ue();
    let _pps = b.ue();
    let frame_num = b.u(4);
    let idr_pic_id = (nal_type == 5).then(|| b.ue());
    SliceStart {
        first_mb,
        slice_type,
        frame_num,
        idr_pic_id,
    }
}

/// The first slice of every picture: (nal_ref_idc, nal_unit_type, header start).
pub fn pictures(stream: &[u8]) -> Vec<(u8, u8, SliceStart)> {
    nal_units(stream)
        .into_iter()
        .filter(|(_, t, _)| *t == 1 || *t == 5)
        .map(|(r, t, rbsp)| (r, t, slice_start(t, &rbsp)))
        .filter(|(_, _, s)| s.first_mb == 0)
        .collect()
}
