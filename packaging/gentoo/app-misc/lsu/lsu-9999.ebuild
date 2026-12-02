# Copyright (c) 2026-2027 l5yth
# SPDX-License-Identifier: Apache-2.0

EAPI=8

inherit cargo git-r3

DESCRIPTION="Terminal UI for systemd services and latest journal lines"
HOMEPAGE="https://github.com/l5yth/lsu"
EGIT_REPO_URI="https://github.com/l5yth/lsu.git"

LICENSE="Apache-2.0"
SLOT="0"
KEYWORDS=""
IUSE=""
PROPERTIES="live"

RDEPEND="
	sys-apps/systemd
"
BDEPEND="
	dev-vcs/git
	|| ( dev-lang/rust dev-lang/rust-bin )
"

src_unpack() {
	git-r3_src_unpack
	pushd "${S}" > /dev/null || die
	cargo_live_src_unpack
	popd > /dev/null || die
}

src_compile() {
	cargo_src_compile --locked --bin lsu
}

src_test() {
	cargo_src_test --locked --all-features
}

src_install() {
	dobin "$(cargo_target_dir)/lsu"
	einstalldocs
}
