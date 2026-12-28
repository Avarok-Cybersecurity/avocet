//! 5.11.39 and its context derivations in 8.3.2, for one square DCT or ADST block at a time.

use super::symbol::SymbolDecoder;
use av1_floor::coeffs::Cdfs;
use av1_floor::generated::tables::*;

/// Sig_Ref_Diff_Offset and Mag_Ref_Offset_With_Tx_Class for TX_CLASS_2D: (row, column).
const SIG: [(usize, usize); 5] = [(0, 1), (1, 0), (1, 1), (0, 2), (2, 0)];
const MAG: [(usize, usize); 3] = [(0, 1), (1, 0), (1, 1)];

/// Reads one block: its levels in raster order, culLevel and dcCategory.
pub fn read(
    d: &mut SymbolDecoder,
    f: &mut Cdfs,
    size: usize,
    plane: usize,
    skip: usize,
    sign: usize,
) -> (Vec<i32>, u8, u8) {
    let n = 4usize << size;
    let mut quant = vec![0i32; n * n];
    if d.symbol(&mut f.txb_skip[size][skip]) == 1 {
        return (quant, 0, 0);
    }
    let scan: &[u16] = [
        &DEFAULT_SCAN_4X4[..],
        &DEFAULT_SCAN_8X8,
        &DEFAULT_SCAN_16X16,
        &DEFAULT_SCAN_32X32,
    ][size];
    let pt = 1 + match size {
        0 => d.symbol(&mut f.eob16[plane][0]),
        1 => d.symbol(&mut f.eob64[plane][0]),
        2 => d.symbol(&mut f.eob256[plane][0]),
        _ => d.symbol(&mut f.eob1024[plane]),
    };
    let mut eob = if pt < 2 { pt } else { (1 << (pt - 2)) + 1 };
    if pt >= 3 {
        if d.symbol(&mut f.eob_extra[size][plane][pt - 3]) == 1 {
            eob += 1 << (pt - 3);
        }
        for i in 1..pt - 2 {
            if d.literal(1) == 1 {
                eob += 1 << (pt - 2 - 1 - i);
            }
        }
    }
    for c in (0..eob).rev() {
        let pos = usize::from(scan[c]);
        let (row, col) = (pos / n, pos % n);
        let near = |quant: &[i32], at: &[(usize, usize)], most: i32| -> usize {
            let inside = at
                .iter()
                .map(|(r, c)| (row + r, col + c))
                .filter(|&(r, c)| r < n && c < n);
            inside.map(|(r, c)| quant[r * n + c].min(most) as usize).sum()
        };
        let mut level = if c == eob - 1 {
            let ctx = if c == 0 {
                0
            } else if c <= n * n / 8 {
                1
            } else if c <= n * n / 4 {
                2
            } else {
                3
            };
            1 + d.symbol(&mut f.base_eob[size][plane][ctx])
        } else {
            let mag = near(&quant, &SIG, 3).div_ceil(2).min(4);
            let ctx = if pos == 0 {
                0
            } else {
                mag + usize::from(COEFF_BASE_CTX_OFFSET[size][row.min(4)][col.min(4)])
            };
            d.symbol(&mut f.base[size][plane][ctx])
        };
        if level > 2 {
            for _ in 0..4 {
                let mag = near(&quant, &MAG, 15).div_ceil(2).min(6);
                let ctx = if pos == 0 {
                    mag
                } else if row < 2 && col < 2 {
                    mag + 7
                } else {
                    mag + 14
                };
                let more = d.symbol(&mut f.br[size.min(3)][plane][ctx]);
                level += more;
                if more < 3 {
                    break;
                }
            }
        }
        quant[pos] = level as i32;
    }
    let (mut sum, mut dc) = (0, 0);
    for (c, &pos) in scan[..eob].iter().enumerate() {
        let v = &mut quant[usize::from(pos)];
        let negative = *v != 0
            && if c == 0 {
                d.symbol(&mut f.dc_sign[plane][sign]) == 1
            } else {
                d.literal(1) == 1
            };
        if *v > 14 {
            let mut length = 1;
            while d.literal(1) == 0 {
                length += 1;
            }
            let x = (0..length - 1).fold(1, |x, _| 2 * x + d.literal(1) as i32);
            *v = x + 14;
        }
        if pos == 0 && *v > 0 {
            dc = if negative { 1 } else { 2 };
        }
        sum += *v;
        if negative {
            *v = -*v;
        }
    }
    (quant, sum.min(63) as u8, dc)
}
