#!/usr/bin/env bash
# Run from any directory. The parent workspace needs none of these tools.
set -euo pipefail
cd "$(dirname "$0")"

# libtest succeeds even when a filter selects zero tests. Confirm that
# each built suite has its active control before relying on the exit code.
codec_tests() {
    local suite=$1 selection=$2 name=swaps::codec_controls listed ignored
    shift 2
    local -a run=(cargo test --quiet --locked --features controls --test "$suite" "$@")
    local -a list=(--list --format terse --color never --exact "$name")
    listed=$("${run[@]}" -- "${list[@]}")
    ignored=$("${run[@]}" -- "${list[@]}" --ignored)
    if [[ "$listed" != "$name: test" || -n "$ignored" ]]; then
        echo "$suite must register $name as an active test" >&2
        exit 1
    fi
    if [[ $selection == only ]]; then
        "${run[@]}" -- --exact "$name"
    else
        "${run[@]}"
    fi
}

check_identity() {
    codec_tests identity all
    cargo test --quiet --locked --manifest-path ../Cargo.toml \
        -p sh4 -p allegrex -p r5900 -p m68000 -p rp2a03 -p huc6280 -p w65c816 \
        --test source_conversions --test manual_cpu_fpu_coverage --test vmmul \
        --test manual_first_word_space --test mmi_register_fields --test source_opcode_matrix \
        --test manual_opcode_matrix --test wdc_opcode_matrix
    cargo test --quiet --locked --manifest-path ../Cargo.toml -p vr4300 --test profile_census
    cargo test --quiet --locked --manifest-path ../Cargo.toml -p z80 \
        --test encoding_boundaries --test source_semantics
}

check_modes() {
    codec_tests modes all --release
}

check_controls() {
    codec_tests identity only --release
    codec_tests modes only --release
}

check_lean() (
    cd lean
    lake build
    lake env leanchecker Proofs
    lake env lean -DwarningAsError=true Audit.lean
)

compare_rust() {
    (cd lean && lake env lean -DwarningAsError=true --run Cases.lean) |
        cargo run --quiet --locked --features profiles --bin compare
}

compare_fields() {
    (cd lean && lake env lean -DwarningAsError=true --run CodecCases.lean) |
        cargo run --quiet --locked --features profiles --bin fields
}

compare_addresses() {
    (cd lean && lake env lean -DwarningAsError=true --run AddressCases.lean) |
        cargo run --quiet --locked --features profiles --bin addresses
}

compare_conditions() {
    (cd lean && lake env lean -DwarningAsError=true --run ConditionCases.lean) |
        cargo run --quiet --locked --features profiles --bin conditions
}

compare_assembly() {
    (cd lean && lake env lean -DwarningAsError=true --run AssemblyCases.lean) |
        cargo run --quiet --locked --features profiles --bin assembly
}

compare_analysis() {
    (cd lean && lake env lean -DwarningAsError=true --run AnalysisCases.lean) |
        cargo run --quiet --locked --features analysis --bin analysis
}

compare_effects() {
    (cd lean && lake env lean -DwarningAsError=true --run EffectCases.lean) |
        cargo run --quiet --locked --features analysis --bin effects
    compare_implicit
}

compare_implicit() {
    (cd lean && lake env lean -DwarningAsError=true --run ImplicitCases.lean "$@") |
        cargo run --quiet --locked --features profiles --bin implicit -- "$@"
}

compare_hooks() {
    (cd lean && lake env lean -DwarningAsError=true --run HooksCases.lean) |
        cargo run --quiet --locked --features hooks --bin hooks
}

compare_contracts() {
    (cd lean && lake env lean -DwarningAsError=true --run ContractCases.lean) |
        cargo run --quiet --locked --features contracts --bin contracts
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
    local group
    local selected="${1:-all}"
    local manifest=../Cargo.toml
    local -a run=(cargo kani --lib --output-format terse)
    local -a groups=(core risc variable intel direct extensions assembly analysis profiles effects tables contracts hooks)
    case "$selected" in
        all|controls) ;;
        core|risc|variable|intel|direct|extensions|assembly|analysis|profiles|effects|tables|contracts|hooks) groups=("$selected") ;;
        *) usage ;;
    esac
    if [[ -x "$tools/bin/cargo-kani" ]]; then
        use_local_kani
    fi
    bash controls/kani.sh
    if [[ $selected == controls ]]; then return 0; fi
    cargo metadata --locked --format-version 1 >/dev/null
    # Some harnesses use private implementation functions in the parent workspace.
    if [[ $selected != risc ]]; then
        cargo metadata --locked --manifest-path "$manifest" --format-version 1 >/dev/null
    fi
    for group in "${groups[@]}"; do
        case "$group" in
            core)
                "${run[@]}" --features codecs
                "${run[@]}" --manifest-path "$manifest" -p typed-isa-core --harness encoding::proofs::
                "${run[@]}" --manifest-path "$manifest" -p sh4 -p w65c816 --harness semantics::proofs::
                ;;
            risc) "${run[@]}" --features risc --harness risc:: ;;
            variable)
                "${run[@]}" --features variable --harness variable::
                "${run[@]}" --manifest-path "$manifest" -p m68000 -p v30 -p v30mz --harness semantics::proofs::
                ;;
            assembly)
                "${run[@]}" --manifest-path "$manifest" -p m68000 --harness assembler::proofs::
                "${run[@]}" --manifest-path "$manifest" -p typed-isa-core --harness assembly::proofs:: --harness flow::paths::work::proofs:: --harness flow::slots::proofs::
                "${run[@]}" --manifest-path "$manifest" -p w65c816 -p sh4 -p vr4300 -p arm7tdmi --harness semantics::arrival::
                ;;
            effects)
                "${run[@]}" --manifest-path "$manifest" -p allegrex -p arm7tdmi -p arm946e-s -p m68000 -p sh2 -p sh4 \
                    -p tlcs900h -p v30 -p v30mz -p w65c816 --harness ::effects::
                ;;
            analysis)
                "${run[@]}" --manifest-path "$manifest" -p program-analysis --features huc6280,v30mz \
                    --harness choices::proofs:: --harness proofs::operands:: \
                    --harness proofs::lanes:: --harness proofs::flow:: --harness proofs::conditions:: \
                    --harness memory:: --harness frames:: --harness guarded::
                ;;
            profiles)
                "${run[@]}" --manifest-path "$manifest" -p program-analysis --no-default-features \
                    --features i386,powerpc-gekko-750cl,r5900,tlcs900h,v810,vr4300 \
                    --harness memory::i386::proofs:: --harness memory::powerpc::proofs:: \
                    --harness memory::r5900::proofs:: --harness memory::tlcs900h::proofs:: \
                    --harness memory::v810::proofs:: --harness memory::vr4300::proofs:: \
                    --harness guarded::i386::proofs:: --harness guarded::powerpc::proofs:: --harness guarded::mips::wide_proofs:: \
                    --harness guarded::v810::proofs:: --harness guarded::tlcs900h::proofs:: \
                    --harness calls::wide::proofs::
                ;;
            hooks)
                "${run[@]}" --manifest-path "$manifest" -p checked-replacement -p checked-trampoline --harness proofs::
                "${run[@]}" --manifest-path "$manifest" -p w65c816 --features expected-write --harness writes::proofs::
                ;;
            contracts)
                "${run[@]}" --manifest-path "$manifest" -p program-analysis \
                    --harness proofs::registers:: --harness values::proofs:: --harness writes::proofs:: \
                    --harness calls:: --harness dispatch:: --harness routines::
                "${run[@]}" --manifest-path "$manifest" -p expected-write --harness proofs::
                ;;
            tables)
                "${run[@]}" --manifest-path "$manifest" -p program-analysis \
                    --no-default-features --harness bounds::strided::proofs:: --harness bounds::proofs::
                ;;
            direct) "${run[@]}" --features direct --harness direct:: ;;
            extensions)
                "${run[@]}" --features extensions --harness extensions::
                "${run[@]}" --manifest-path "$manifest" -p i386 --harness codec::operand_boundary::
                ;;
            intel)
                "${run[@]}" --features intel --harness intel::
                "${run[@]}" --manifest-path "$manifest" -p i386 --harness semantics::proofs::
                ;;
        esac
    done
)

compare_all() {
    check_identity
    check_modes
    check_lean
    compare_rust
    compare_fields
    compare_addresses
    compare_conditions
    compare_assembly
    compare_analysis
    compare_effects
    compare_contracts
    compare_hooks
}

usage() {
    echo "Usage: $0 [identity|modes|controls|sweep|lean|fields|addresses|conditions|assembly|analysis|effects|implicit [group]|contracts|hooks|compare|setup-kani|kani [controls|core|risc|variable|intel|direct|extensions|assembly|analysis|profiles|effects|tables|contracts|hooks|all]|all]" >&2
    exit 2
}

if (( $# > 2 )) || { (( $# == 2 )) && [[ $1 != kani && $1 != implicit ]]; }; then
    usage
fi
case "${1:-all}" in
    identity) check_identity ;;
    modes) check_modes ;;
    controls) check_controls ;;
    sweep)
        RUST_TEST_THREADS=${RUST_TEST_THREADS:-2} \
            cargo test --locked --release --features analysis --test sweep -- --include-ignored
        ;;
    lean) check_lean ;;
    fields) check_lean; compare_fields ;;
    addresses) check_lean; compare_addresses ;;
    conditions) check_lean; compare_conditions ;;
    assembly) check_lean; compare_assembly ;;
    analysis) check_lean; compare_analysis ;;
    effects) check_lean; compare_effects ;;
    implicit)
        shift
        (cd lean && lake build EffectInputs.Implicit)
        compare_implicit "$@"
        ;;
    contracts) check_lean; compare_contracts ;;
    hooks) check_lean; compare_hooks ;;
    compare) compare_all ;;
    setup-kani) setup_kani ;;
    kani) check_kani "${2:-all}" ;;
    all) compare_all; check_kani ;;
    *) usage ;;
esac
