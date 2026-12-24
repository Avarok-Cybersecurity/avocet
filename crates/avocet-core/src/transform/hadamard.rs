//! DC transforms: the 4x4 Hadamard of Intra_16x16 luma DC (8.5.10, Equation 8-320) and the
//! 2x2 transform of 4:2:0 chroma DC (8.5.11.1, Equation 8-324).

const H4: [[i32; 4]; 4] = [[1, 1, 1, 1], [1, 1, -1, -1], [1, -1, -1, 1], [1, -1, 1, -1]];

/// H c H for the symmetric 4x4 matrix H of Equation 8-320.
fn hadamard4(c: &[i32; 16]) -> [i32; 16] {
    let mut t = [0i32; 16];
    for i in 0..4 {
        for j in 0..4 {
            t[4 * i + j] = (0..4).map(|k| H4[i][k] * c[4 * k + j]).sum();
        }
    }
    let mut f = [0i32; 16];
    for i in 0..4 {
        for j in 0..4 {
            f[4 * i + j] = (0..4).map(|k| t[4 * i + k] * H4[k][j]).sum();
        }
    }
    f
}

/// Inverse luma DC transform f = H c H (8-320); the result is scaled by `scale::luma_dc`.
pub fn inverse_luma_dc(c: &[i32; 16]) -> [i32; 16] {
    hadamard4(c)
}

/// Forward luma DC transform of the 16 block DCs (row i, column j = block row and column),
/// halved (truncating toward zero) so that the quantised DC levels have the scale that
/// `scale::luma_dc` expects (see `quant::quant_luma_dc`).
pub fn forward_luma_dc(dc: &[i32; 16]) -> [i32; 16] {
    hadamard4(dc).map(|v| v / 2)
}

/// 2x2 transform [[1,1],[1,-1]] c [[1,1],[1,-1]] (8-324); self-inverse up to a factor 4.
pub fn chroma_dc(c: &[i32; 4]) -> [i32; 4] {
    let (a, b, d, e) = (c[0] + c[1], c[0] - c[1], c[2] + c[3], c[2] - c[3]);
    [a + d, b + e, a - d, b - e]
}
