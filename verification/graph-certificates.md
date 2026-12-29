# Checking graph certificates

## Independent specification

An arrival proposal names a set of concrete states at each structural
instruction. A start includes all states compatible with the supplied
entry, including every unbound register. It remains an obligation when
a loop returns to the first instruction. An unknown register covers
every value. A finite proposal must contain every required alternative.
It cannot stand in for an unconstrained register. A precision loss is
acceptable only in the direction of inclusion.

To accept a proposal the checker must establish three conditions.

1. Every start is included.
2. For every listed arrival, every normal successor is included at its
   own destination. Initial and backedge states are both required.
3. Every data access that can execute is resolved and permitted under
   the policy given to the checker. Code bytes, instruction placement,
   bindings and permissions cannot come from the proposal.

An accepted superset may include unreachable states. They must meet the
same obligations. There is no requirement to compute the least fixed
point. An extra state cannot grant a permission. Exits outside the
structural graph remain the caller's responsibility.

## Repeats

Use [Zilog and WDC whole-instruction rules](repeat-graphs.md). Replace
only the internal self-edge of an actual repeat. A normal self-loop still
requires closure. LDIR with BC=2 at HL=12ffh and DE=80ffh must read
12ffh and 1300h, write 80ffh and 8100h and resume at DE=8101h.
CPIR at HL=12feh with BC=3 must cover HL=12ffh,1300h,1301h paired
with BC=2,1,0. The checker must reject a list with correct sets of
individual bytes but wrong pairs. A long search may instead forget
every written register while keeping the other registers. Its entire
read footprint is still required.

## What the proof establishes

[The Lean verifier](lean/Proofs/GraphCertificates.lean) checks membership
of each initial and successor row under the same key and checks permissions
at every listed row. It proves componentwise inclusion implies concrete
tuple inclusion. Its soundness theorem covers every arrival, ordinary
access and permitted prefix of every legal repeat, by induction over the
[execution relation](lean/Proofs/RepeatGraph.lean). The local hypotheses
are stated separately for seeds, instruction effects, legal stops and
access decisions. They concern individual instructions. There is no
assumption that the proposed solution is closed or that the solver ever
reaches a fixed point.

This is a mathematical verifier with explicit hypotheses. It does not
translate or prove the Rust implementation. The [32 repeat
cases](lean/AnalysisInputs/GraphCertificates.lean) and [Rust
comparison](compare/analysis/graph_certificates.rs) exercise both
checkers on complete, missing, incorrectly paired and widened claims
under independently varied grants. Kani proves inclusion for two
arbitrary register cells, with a concrete witness whenever it fails.

The [repeat checker](../crates/program-analysis/src/memory/block/graph/certificate.rs)
uses the structural graph, instruction facts, local register expressions,
block construction, indexed steps, exit projections and policy. It has no
work queue and reads no saved block or outgoing value. Its
[tests](../crates/program-analysis/tests/repeat_certificates.rs)
detected ten local negative controls affecting the seed, shape, unknown
direction, widening, early stops, continuation, ordinary self-edge,
last read, writes or ordinary memory obligations.

## Whole images

The `every_entry` theorem requires a nonempty list of starts and exact
length equality before pairing proposals by index. Every original entry
then has a matching proposal accepted by the local verifier.
[Image checks](../crates/program-analysis/tests/image_certificates.rs)
also challenge mapped writes, detached code, changed grants, missing
and extra proposals, swapped entries at one PC and invalid external
destinations. Six local negative controls changed the length requirement,
entry selection, fixed image protection, write mapping, external mapping
or permission choice. All caused test failures. Complete checks still
depend on the original [structural boundary checks](entry-checks.md).
