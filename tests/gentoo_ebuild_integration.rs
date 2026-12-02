/*
   Copyright (C) 2026-2027 l5yth

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
*/

//! Contract tests for the Gentoo live ebuild,
//! `packaging/gentoo/app-misc/lsu/lsu-9999.ebuild`.
//!
//! The ebuild must not depend on `cargo.eclass` internals:
//!
//! - Since gentoo.git commit `0ed513f46179` (2026-11-08),
//!   `cargo_live_src_unpack` no longer enters `${S}`: it runs `cargo fetch`
//!   and `cargo vendor` in the caller's working directory. Portage starts
//!   `src_unpack` in `${WORKDIR}`, so the ebuild has to enter `${S}` itself.
//! - Cargo writes the binary to the directory `cargo_target_dir` reports:
//!   `target/release`, but `target/debug` under `USE=debug` and
//!   `target/<abi>/release` when cross-compiling. `src_install` has to take
//!   the binary from there, not from a fixed path.
//!
//! Each test sources the real ebuild in `bash`, stands in for the eclass and
//! Portage functions the phase calls, and runs the phase from the directory
//! Portage starts it in. No Gentoo system or network access is needed.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// Bash harness, run as `bash -c HARNESS harness <phase> <ebuild> <manifest>`.
///
/// It stubs the Portage helpers the ebuild needs at source time (`inherit`,
/// `die`), sources the ebuild, replaces the functions its phases call, and
/// runs `src_<phase>` (`unpack` or `install`) from the directory Portage
/// starts that phase in:
///
/// - `git-r3_src_unpack` checks the sources out into `${S}`; its double
///   creates `${S}` and copies lsu's `Cargo.toml` into it.
/// - `cargo_live_src_unpack` runs `"${CARGO}"` in the caller's working
///   directory; its double asks cargo which manifest it resolves from there
///   and dies unless that is `${S}/Cargo.toml`. Run from `${WORKDIR}`, cargo
///   fails exactly as in the Gentoo build: ``could not find `Cargo.toml` ``.
/// - `cargo_target_dir` reports where cargo put the build; its double
///   returns `${LSU_TARGET_DIR}`.
/// - `dobin` dies when the file to install does not exist, as Portage's does;
///   `einstalldocs` does nothing.
const HARNESS: &str = r#"
phase=$1
ebuild=$2
lsu_manifest=$3
inherit() { :; }
die() { echo "die: ${*:-(no error message)}" >&2; exit 1; }
source "${ebuild}" || die "cannot source ${ebuild}"
git-r3_src_unpack() {
	mkdir -p "${S}" || die
	cp "${lsu_manifest}" "${S}/Cargo.toml" || die
}
cargo_live_src_unpack() {
	local manifest
	manifest=$("${CARGO}" locate-project --message-format plain) || die
	[[ ${manifest} -ef ${S}/Cargo.toml ]] || die "cargo resolved ${manifest}"
}
cargo_target_dir() { echo "${LSU_TARGET_DIR}"; }
dobin() { [[ -f ${1} ]] || die "dobin: ${1} does not exist"; }
einstalldocs() { :; }
case ${phase} in
	unpack) cd "${WORKDIR}" || die ;;
	install) cd "${S}" || die ;;
	*) die "unknown phase ${phase}" ;;
esac
"src_${phase}"
"#;

/// Tells apart the scratch trees of tests that run in one process.
static SCRATCH_SEQ: AtomicUsize = AtomicUsize::new(0);

/// Scratch tree for one harness run, laid out as Portage lays out a build:
/// `<root>/work` is `${WORKDIR}` and `<root>/work/lsu-9999` is `${S}`.
/// Removed again on drop.
struct Scratch(PathBuf);

impl Scratch {
    /// Creates a fresh, uniquely named root under the system temp dir, with
    /// an empty `${WORKDIR}` in it.
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let seq = SCRATCH_SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!("lsu-ebuild-{}-{seq}-{nanos}", process::id());
        let scratch = Self(std::env::temp_dir().join(name));
        fs::create_dir(&scratch.0).expect("create scratch dir");
        fs::create_dir(scratch.workdir()).expect("create WORKDIR");
        scratch
    }

    /// `${WORKDIR}`, where Portage starts `src_unpack`.
    fn workdir(&self) -> PathBuf {
        self.0.join("work")
    }

    /// `${S}`, the checkout, where Portage starts `src_install`.
    fn s(&self) -> PathBuf {
        self.workdir().join("lsu-9999")
    }

    /// Runs `src_<phase>` of the real ebuild in [`HARNESS`], with the
    /// `cargo_target_dir` double reporting `target_dir`.
    fn run_phase(&self, phase: &str, target_dir: &str) -> Output {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        Command::new("bash")
            .arg("-c")
            .arg(HARNESS)
            .arg("harness")
            .arg(phase)
            .arg(root.join("packaging/gentoo/app-misc/lsu/lsu-9999.ebuild"))
            .arg(root.join("Cargo.toml"))
            .env("WORKDIR", self.workdir())
            .env("S", self.s())
            .env("CARGO", env!("CARGO"))
            .env("LSU_TARGET_DIR", target_dir)
            // A BASH_ENV startup file would run before the harness.
            .env_remove("BASH_ENV")
            .output()
            .expect("run bash")
    }
}

impl Drop for Scratch {
    /// Removes the scratch tree and everything the harness put in it.
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `src_unpack` runs `cargo_live_src_unpack` where cargo resolves lsu's
/// manifest, although Portage starts the phase in `${WORKDIR}`.
#[test]
fn ebuild_src_unpack_runs_cargo_live_src_unpack_inside_s() {
    let out = Scratch::new().run_phase("unpack", "target/release");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "src_unpack failed:\n{stderr}");
}

/// `src_install` installs the binary from the directory `cargo_target_dir`
/// reports: a native release build, `USE=debug`, and a cross build.
#[test]
fn ebuild_src_install_takes_binary_from_cargo_target_dir() {
    for target_dir in [
        "target/release",
        "target/debug",
        "target/aarch64-unknown-linux-gnu/release",
    ] {
        let scratch = Scratch::new();
        let build = scratch.s().join(target_dir);
        fs::create_dir_all(&build).expect("create build dir");
        fs::write(build.join("lsu"), "").expect("create binary");
        let out = scratch.run_phase("install", target_dir);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "src_install, {target_dir}:\n{stderr}");
    }
}
