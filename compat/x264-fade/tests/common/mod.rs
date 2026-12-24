//! Fetching, verifying, building and checking `fade.rs`.

#![allow(dead_code)]

pub mod check;

pub use check::check_fade_stream;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::OnceLock;

const CRATE_URL: &str = "https://static.crates.io/crates/x264/x264-0.5.0.crate";
/// The crates.io index checksum of x264 0.5.0.
const CRATE_SHA256: &str = "bc93ffd258cebeced05f02b73fb291e17fe78a6a99bfcff1091e6606ed0dec92";
const FADE_IN_CRATE: &str = "x264-0.5.0/examples/fade.rs";

fn work_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("x264-fade");
    std::fs::create_dir_all(&dir).expect("work dir");
    dir
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The verified crate archive: `AVOCET_X264_CRATE`, a cached download, or a new download.
fn crate_archive() -> PathBuf {
    let path = std::env::var_os("AVOCET_X264_CRATE").map_or_else(|| work_dir().join("x264-0.5.0.crate"), PathBuf::from);
    if !path.is_file() {
        let status = Command::new("curl")
            .args(["--silent", "--show-error", "--fail", "--location", "--output"])
            .arg(&path)
            .arg(CRATE_URL)
            .status()
            .expect("curl runs");
        assert!(status.success(), "download of {CRATE_URL} failed");
    }
    let digest = hex(&Sha256::digest(std::fs::read(&path).expect("read the crate")));
    assert_eq!(digest, CRATE_SHA256, "{} is not x264 0.5.0", path.display());
    path
}

/// The text of `examples/fade.rs`, extracted from the verified archive into its own
/// directory (and nothing else from the archive).
pub fn fade_source() -> String {
    static SOURCE: OnceLock<String> = OnceLock::new();
    SOURCE
        .get_or_init(|| {
            let archive = crate_archive();
            let out = work_dir().join("extract");
            std::fs::create_dir_all(&out).expect("extract dir");
            let status = Command::new("tar")
                .arg("-xzf")
                .arg(&archive)
                .arg("-C")
                .arg(&out)
                .arg(FADE_IN_CRATE)
                .status()
                .expect("tar runs");
            assert!(status.success(), "extracting {FADE_IN_CRATE} failed");
            std::fs::read_to_string(out.join(FADE_IN_CRATE)).expect("fade.rs")
        })
        .clone()
}

/// A crate whose `src/main.rs` is `fade.rs` byte for byte and whose `x264` is avocet; built
/// once per test run. Returns the executable.
pub fn build_fade() -> PathBuf {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let root = work_dir().join("fade-crate");
        std::fs::create_dir_all(root.join("src")).expect("crate dir");
        let avocet = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/avocet");
        let manifest = format!(
            "[package]\nname = \"fade\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n[workspace]\n\n\
             [dependencies]\nx264 = {{ package = \"avocet\", path = {:?} }}\n",
            avocet.canonicalize().expect("avocet path")
        );
        std::fs::write(root.join("Cargo.toml"), manifest).expect("manifest");
        std::fs::write(root.join("src/main.rs"), fade_source()).expect("main.rs");
        let target = work_dir().join("fade-target");
        let status = Command::new(env!("CARGO"))
            .args(["build", "--release", "--quiet", "--manifest-path"])
            .arg(root.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&target)
            .status()
            .expect("cargo runs");
        assert!(status.success(), "fade.rs does not compile against avocet");
        target
            .join("release")
            .join(format!("fade{}", std::env::consts::EXE_SUFFIX))
    })
    .clone()
}

/// Runs `exe` in a fresh directory (fade writes `fade.h264` into its working directory).
pub fn run(exe: &Path) -> (ExitStatus, tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("run dir");
    let out = Command::new(exe).current_dir(dir.path()).output().expect("fade runs");
    (out.status, dir, String::from_utf8_lossy(&out.stderr).into_owned())
}
