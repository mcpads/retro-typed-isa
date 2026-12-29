#!/usr/bin/env bash
# Both standalone and Cargo Kani use the selected bundle and its default solver.
set -euo pipefail
if [[ $(cargo kani --version) != $'Kani Rust Verifier 0.69.0 (cargo plugin)\nCBMC 6.11.0' ]]; then
    echo "Run verification/check.sh setup-kani to install the expected Kani and CBMC." >&2
    exit 1
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/isa-kani.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cp "$(dirname "$0")/product.rs" "$work"
cd "$work"

# Match one complete Kani 0.69.0 report. A missing harness, prover error,
# unrelated failure or successful proof of the wrong product must stop CI.
check() {
    local name=$1 result=0
    kani product.rs --exact --harness "$name" --output-format terse >report 2>&1 || result=$?
    if ! awk -v name="$name" -v result="$result" '
        NR == 1 && $0 == "Kani Rust Verifier 0.69.0 (standalone)" { version++ }
        NR == 2 && $0 == "CBMC 6.11.0" { version++ }
        /^Checking harness / { selected++; matched += ($0 == "Checking harness " name "...") }
        $1 == "**" && $3 == "of" && $5 == "failed" {
            checks++
            nfailed = $2
            total = $4
            if (name != "wrong_product" && NF != 5) exit 1
        }
        /^Failed Checks:/ { failed++; target += ($0 == "Failed Checks: assertion failed: bytes == 80") }
        /^VERIFICATION:- / { reports++; status = $0 }
        /^Complete - / { summaries++; summary = $0 }
        END {
            if (checks != 1 || total < 2) exit 1
            if (version != 2 || selected != 1 || matched != 1 || reports != 1 || summaries != 1) exit 1
            if (name == "wrong_product") {
                if (result != 1 || nfailed != 1 || failed != 1 || target != 1 || status != "VERIFICATION:- FAILED") exit 1
                if (summary != "Complete - 0 successfully verified harnesses, 1 failures, 1 total.") exit 1
            } else {
                if (result != 0 || nfailed != 0 || failed || status != "VERIFICATION:- SUCCESSFUL") exit 1
                if (summary != "Complete - 1 successfully verified harnesses, 0 failures, 1 total.") exit 1
            }
        }
    ' report; then
        cat report >&2
        echo "Unexpected arithmetic control result for $name (exit $result)" >&2
        exit 1
    fi
}
check product_and_flag
check two_items
check wrong_product
echo "Kani controls passed. The product and its overflow flag held, and 20 * 2 == 80 was rejected."
