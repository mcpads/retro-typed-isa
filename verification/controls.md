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

## Encoder and decoder agreement

Run `verification/check.sh controls`. The same checks run in `identity`
and `modes`, including in CI. The runner first queries each compiled
test binary for the exact name `swaps::codec_controls`. A missing or
ignored control fails even though a zero-test run normally exits with
success. [Identity](identity/swaps.rs) names 21
profiles and [modes](modes/swaps.rs) names ten. Each list pins the exact
profile identifiers and rejects duplicates or omissions.

Each control names a real manual fixture, a location and two encodings
of equal length. For example, SH-4 PR=1 SZ=0 uses `AD F0` and `BD F0`
for FCNVSD and FCNVDS. The [collector](controls/codec.rs) requires that
the named test actually visits both rows at that PC and supplies distinct
typed instructions. The regular checks still run on the entire fixture.
The expected instruction is never taken from the production decoder.

For each profile, swap the two byte strings after encoding, before
decoding, then on both sides. For the faulty decoder retain the original
source bytes while returning the other meaning. On both rows require
the [same comparison](pair.rs) to identify the exact faulty side or
both. In the coupled case, also require both conventional round trips
to succeed. This gives 93 faults across 31 profiles, each observed from
both directions. A separate control keeps the right instruction but
changes the consumed source. The 80386 controls check different typed
operands and the RP2A03 and HuC6280 controls check different semantic
forms even when instructions retain their spelling.

The collector and swaps live entirely in the verification tests.
These are specific transpositions at the public boundary. They measure
sensitivity to these errors, without estimating detection rates for
unrelated changes or certifying the original manual transcription.
