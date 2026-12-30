# Checking conditional control

[Public queries](../reference/analysis/guarded.md) · [Profile boundaries](guarded-coverage.md) · [Analysis stream](analysis.md)

Run `verification/check.sh analysis` and `verification/check.sh kani profiles`.
Expected rows come from Lean. The Rust receivers independently choose raw
instructions and inputs, check placement and query the public solver. A
successful comparison establishes the listed observations on the fixtures.
Normal completion, initial register contracts and stable memory remain
assumptions throughout.

## PowerPC

The [model](lean/Proofs/PowerGuards.lean) reads the IBM BO table as
conditions on the incoming count. For every 32-bit count it proves agreement
with the decrement-first pseudocode and independence from prediction.
It relates the LT, GT, EQ and SO positions to integer order and tests the
fallthrough store against a missing byte. See the [Gekko manual, BC through
CMPLI](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=359)
and [750CL §2.3.4.4](https://fail0verflow.com/media/files/ppc_750cl.pdf#page=109).

The [768 cases](lean/AnalysisInputs/PowerGuards.lean) use both processors,
CR0 and CR6, eight comparison inputs, CTR values 0, 1 and 2, and eight
conditional BO classes. Each class has both prediction settings across
the fields. The [receiver](compare/analysis/power_guards.rs) compares the
incoming mask, selected bit, new count, branch direction, reachability and
last-byte denial. It also checks the solver's certificate and the prepared
image. [Three symbolic checks](../crates/program-analysis/src/guarded/powerpc/proofs.rs)
cover missing BO inputs, the CR truth tables with aliased sources and
the signed and unsigned immediate comparisons.
