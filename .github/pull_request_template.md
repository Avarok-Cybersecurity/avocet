## What this changes

<!-- One or two sentences. Link the issue if there is one. -->

## Checklist

- [ ] Clean room: I did not consult the source of x264, FFmpeg's codecs or any other GPL/LGPL codec for this change and copied no such code; inputs were `docs/spec/`, `docs/design/` (whose macroblock pipeline and threading design drew on design notes written from a reading of x264's source, as `NOTICE` says), the H.264 standard and permissive projects' documentation
- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings` passes
- [ ] `cargo test --workspace --all-features` passes, including conformance (FFmpeg and OpenH264 decode bit-exactly)
- [ ] `cargo doc --workspace --no-deps --all-features` is warning-free, and new public items have doc comments
- [ ] `bash scripts/guards.sh` passes (the line guard: every tracked `.rs` file is 250 lines or fewer)
- [ ] No `unsafe` in `avocet-core` and no I/O there (`#![forbid(unsafe_code)]` stays)
- [ ] No panic beyond the ones the API documents
- [ ] Output is still independent of thread count
- [ ] Negative control: each new check was shown to fail once (how: <!-- e.g. flipped one sign in quant.rs, test went red, restored -->)
- [ ] `docs/COMPAT.md` updated if behaviour visible to an x264 user changed
- [ ] `CHANGELOG.md` updated under `[Unreleased]` if this changes observable behaviour
- [ ] Title follows conventional commit style, e.g. `feat(cabac): residual block coding`

## Notes for the reviewer

<!-- Anything non-obvious: a clause of the standard, a tradeoff, a fixture that had to be regenerated. -->
