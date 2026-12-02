/*
   Copyright (C) 2026 l5yth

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

//! Contract test for the Gentoo live ebuild,
//! `packaging/gentoo/app-misc/lsu/lsu-9999.ebuild`.
//!
//! Since gentoo.git commit `0ed513f46179` (2026-11-08), `cargo.eclass`'s
//! `cargo_live_src_unpack` no longer enters `${S}`: it runs `cargo fetch`
//! and `cargo vendor` in the caller's working directory. Portage starts
//! `src_unpack` in `${WORKDIR}`, so the ebuild has to enter `${S}` itself.
//!
//! The test sources the real ebuild in `bash`, stands in for the two eclass
//! functions its `src_unpack` calls, and runs `src_unpack` from `${WORKDIR}`
//! as Portage does. It needs neither a Gentoo system nor network access.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Command},
    time::{SystemTime, UNIX_EPOCH},
};

/// Bash harness, run as `bash -c HARNESS harness <ebuild> <manifest>`.
///
/// It stubs the Portage helpers the ebuild needs (`inherit`, `die`), sources
/// the ebuild, and replaces the eclass functions `src_unpack` calls:
///
/// - `git-r3_src_unpack` checks the sources out into `${S}`; its double
///   creates `${S}` and copies lsu's `Cargo.toml` into it.
/// - `cargo_live_src_unpack` runs `"${CARGO}"` in the caller's working
///   directory; its double asks cargo which manifest it resolves from there
///   and dies unless that is `${S}/Cargo.toml`. Run from `${WORKDIR}`, cargo
///   fails exactly as in the Gentoo build: ``could not find `Cargo.toml` ``.
const HARNESS: &str = r#"
ebuild=$1
lsu_manifest=$2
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
cd "${WORKDIR}" || die
src_unpack
"#;

/// Scratch directory for one test run; removed again on drop.
struct Scratch(PathBuf);

impl Scratch {
    /// Creates a fresh, uniquely named directory under the system temp dir.
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let name = format!("lsu-ebuild-{}-{nanos}", process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).expect("create scratch dir");
        Self(dir)
    }
}

impl Drop for Scratch {
    /// Removes the scratch directory and everything the harness put in it.
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `src_unpack` runs `cargo_live_src_unpack` where cargo resolves lsu's
/// manifest, although Portage starts the phase in `${WORKDIR}`.
#[test]
fn ebuild_src_unpack_runs_cargo_live_src_unpack_inside_s() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let scratch = Scratch::new();
    let workdir = scratch.0.join("work");
    fs::create_dir(&workdir).expect("create WORKDIR");

    let out = Command::new("bash")
        .arg("-c")
        .arg(HARNESS)
        .arg("harness")
        .arg(root.join("packaging/gentoo/app-misc/lsu/lsu-9999.ebuild"))
        .arg(root.join("Cargo.toml"))
        .env("WORKDIR", &workdir)
        .env("S", workdir.join("lsu-9999"))
        .env("CARGO", env!("CARGO"))
        // A BASH_ENV startup file would run before the harness.
        .env_remove("BASH_ENV")
        .output()
        .expect("run bash");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "src_unpack failed:\n{stderr}");
}
