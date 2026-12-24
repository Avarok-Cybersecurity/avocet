//! The kernels an `Isa` provides, as plain function pointers. `None` means the portable
//! code (in `avocet-core`) serves that kernel on this ISA.

use crate::isa::{Isa, IsaKind};

/// SAD of a block `h` rows high: `(a, stride_a, b, stride_b, h)`; the width is the kernel's.
pub type SadFn = fn(&[u8], usize, &[u8], usize, usize) -> u32;
/// SADs of one block against four reference blocks with a common stride:
/// `(a, stride_a, [b0, b1, b2, b3], stride_b, h)`.
pub type Sad4Fn = fn(&[u8], usize, [&[u8]; 4], usize, usize) -> [u32; 4];
/// SATD (halved 4x4 Hadamard) of a `w` x `h` block: `(a, stride_a, b, stride_b, w, h)`, `w`
/// 4, 8 or 16 and `h` a multiple of 4 up to 16.
pub type SatdFn = fn(&[u8], usize, &[u8], usize, usize, usize) -> u32;
/// SATD of one 4x4 block given source and prediction in raster order.
pub type Satd4x4Fn = fn(&[u8; 16], &[u8; 16]) -> u32;

/// Every kernel slot; see the type aliases for their contracts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Table {
    pub sad16: Option<SadFn>,
    pub sad8: Option<SadFn>,
    pub sad16_x4: Option<Sad4Fn>,
    pub sad8_x4: Option<Sad4Fn>,
    pub satd: Option<SatdFn>,
    pub satd4x4: Option<Satd4x4Fn>,
}

impl Isa {
    /// The kernels of this ISA.
    pub fn table(self) -> Table {
        match self.kind() {
            IsaKind::Portable => Table::default(),
            #[cfg(target_arch = "aarch64")]
            IsaKind::Neon => crate::neon::table(),
            #[cfg(target_arch = "x86_64")]
            IsaKind::Sse41 => crate::x86::sse41_table(),
            #[cfg(target_arch = "x86_64")]
            IsaKind::Avx2 => crate::x86::avx2_table(),
        }
    }
}
