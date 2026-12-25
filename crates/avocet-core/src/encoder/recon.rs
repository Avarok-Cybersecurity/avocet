//! Which reconstructed pictures the caller reads deblocked.

/// The pictures whose deblocked reconstruction the encoder produces. A picture that no later
/// picture predicts from (a non-reference B picture, or any picture at keyint 1) is read by
/// nothing in the encoder once coded, so its deblocking changes no bit of the stream; it is
/// needed only when the caller reads that picture's reconstruction (a reconstruction dump,
/// PSNR or SSIM, a conformance check against a decoder).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recon {
    /// Every picture is deblocked: `reconstruction()` is what a decoder outputs for each.
    Every,
    /// Only pictures that become references are deblocked; the reconstruction of the
    /// others is left unfiltered and is not what a decoder outputs.
    References,
}
