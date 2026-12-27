# 27. The profile-guided build

`scripts/pgo-build.sh` builds a binary of this repository in three steps: with instrumentation,
the training encodes, and again with their profile. It changes how the compiler lays out and
inlines the code, never a stream; the `pgo` workflow compares 60 streams with the plain build's
on x86-64 and on Arm.

```sh
rustup component add llvm-tools
scripts/pgo-build.sh crates/avocet-cli/Cargo.toml avocet <target dir> '<training command>'
```

It helps whoever builds a binary. A crate that depends on avocet gets nothing from it unless its
own build uses a profile.

## Gain

Same job, plain build against profile-guided build of one encoder commit, seven interleaved
rounds, at one CRF per cell; geometric mean over pedestrian_area, sintel, fourpeople and parkrun,
none of which is in the training set (run 52144494780). Above 1: the profile-guided build is
faster.

| runner, mode | uf 1t | uf 4t | sf 1t | sf 4t | vf 1t | vf 4t |
|---|---:|---:|---:|---:|---:|---:|
| Xeon 8370C, aq | 1.032 | 1.046 | 1.064 | 1.068 | 1.098 | 1.099 |
| EPYC 9V74, psnr | 1.013 | 1.014 | 1.069 | 1.067 | 1.096 | 1.121 |
| M1 (virtual, noisy), aq | 1.075 | 1.029 | 1.073 | 1.061 | 1.106 | 1.168 |
| M1 (virtual, noisy), psnr | 1.057 | 1.105 | 1.060 | 1.099 | 1.125 | 1.152 |

Ultrafast on pedestrian_area at one thread does not gain (0.994 and 0.978 on x86-64).

## Training

`bench/ci/pgo-driver.sh` holds the training set: short cuts of three clips and two fades made
from them, at three presets, two qualities, one and four threads, and every SIMD tier.

- **Code that never trains gets slower.** The first training set had no fade (run 52138062503).
  sintel, the one judged clip that uses weighted prediction, then took 9 to 13 % longer at
  ultrafast; with two fades it is level or better. The fades were added after seeing that, so
  sintel is no longer independent evidence of the gain.
- **SIMD tiers** are trained one by one for the same reason. A profile from a CPU without
  AVX-512 leaves the AVX-512 kernels cold, so train on a CPU that has every tier to be shipped.
- **Judged and held-out clips** are never used; the script refuses them.

The benchmark headline is still the plain build. x264's own binary is a distribution's plain
build too, so a profile-guided avocet against it would have to be labelled as such.
