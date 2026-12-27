#!/usr/bin/env bash
# Run from any directory. The parent workspace needs none of these tools.
set -euo pipefail
cd "$(dirname "$0")"

check_lean() (
    cd lean
    lake build
    lake env leanchecker Proofs
    lake env lean -DwarningAsError=true Audit.lean
)

compare_rust() {
    local budget
    local -a run=(cargo run --quiet --locked --features profiles --bin compare)
    budget=$("${run[@]}" -- --budget)
    (cd lean && lake env lean -DwarningAsError=true --run Cases.lean "$budget") |
        "${run[@]}"
}

compare_addresses() {
    (cd lean && lake env lean -DwarningAsError=true --run AddressCases.lean) |
        cargo run --quiet --locked --features profiles --bin addresses
}

kani_version=0.69.0
tools="$PWD/.tools/kani-$kani_version"

use_local_kani() {
    export PATH="$tools/bin:$PATH"
    export KANI_HOME="$tools/bundle"
    export RUSTUP_HOME="$tools/rustup"
    unset RUSTUP_TOOLCHAIN
}

setup_kani() (
    cargo install --locked --root "$tools" kani-verifier --version "$kani_version"
    use_local_kani
    rustup set profile minimal
    rustup set auto-self-update disable
    "$tools/bin/cargo-kani" setup
)

check_kani() (
    if [[ -x "$tools/bin/cargo-kani" ]]; then
        use_local_kani
    fi
    cargo metadata --locked --format-version 1 >/dev/null
    cargo kani --lib --features codecs --output-format terse
)

case "${1:-all}" in
    lean) check_lean ;;
    addresses) check_lean; compare_addresses ;;
    compare) check_lean; compare_rust; compare_addresses ;;
    setup-kani) setup_kani ;;
    kani) check_kani ;;
    all) check_lean; compare_rust; compare_addresses; check_kani ;;
    *) echo "Usage: $0 [lean|addresses|compare|setup-kani|kani|all]" >&2; exit 2 ;;
esac
