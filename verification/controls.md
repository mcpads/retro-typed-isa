# Testing the verification checks

## Arithmetic control

Every invocation of `verification/check.sh kani` first runs a small
[standalone control](controls/product.rs). To run just that step use
`verification/check.sh kani controls` after [setup](README.md#run-the-checks).
The CI bundle pairs Kani 0.69.0 and CBMC 6.11.0. Both commands leave the
solver at its default.

Multiplying an arbitrary unsigned 64-bit count by 20 must give the low
64 bits and overflow indicator of a 128-bit shift-and-add calculation.
An independent two-element case must cost 40 bytes. A third harness
deliberately requires 80 bytes for the same input. The [runner](controls/kani.sh)
requires that exact assertion to fail, with one selected harness and one
failed check. It rejects unexpected success, missing or failed positive
checks, compilation errors, other failed assertions and unrecognized reports.
The deliberate failure lives outside all Rust libraries and the Cargo Kani
harness collection.

This example exercises checked multiplication, an operation affected by
[a CBMC SMT translation fix](https://github.com/diffblue/cbmc/commit/32441ee38f8b2be63281a88a0df1a585dd4fdc43).
It checks one arithmetic property on the selected installation. It cannot
establish that a prover or translation is sound in general. The [80386
checks](extensions.md) still split construction and emission at the typed
operand boundary.
