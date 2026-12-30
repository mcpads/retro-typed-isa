# Guarded graph certificates

A key consists of the structural point, the incoming assignment of
control flags, and only at a delay slot the sampled decision. The state
is a product of finite sets and unknowns in tracked-location order.
For each possible assignment the checker must rederive the executing
memory operands and every possible combination of next key and register
values. An instruction skipped by its predicate keeps the incoming state.
At a delay slot the owner determines the destination before the slot
changes any flags. An ordinary branch with identical target and fallthrough can share
the successor. The two outcomes can have different slot requirements.
A link to the same address still has an opaque calling arm.

## Challenges specified from the instruction sequences

* [All 31 profiles](guarded-coverage.md#entry-assignments) use externally
  supplied arrivals. Remove the highest key at the entry or at the
  successor separately. Repeat with partial bindings on eight profiles.
* [Thumb MULS and BCS](arm-results.md) require both carry outcomes on
  ARM7TDMI. A proposal omitting the store may pass on ARM946E-S when
  the preceding comparison sets C.
* [Z80 DJNZ](counted-branches.md) at B=2 with a displacement of -2
  revisits the branch at B=1 and reaches the next instruction at B=0.
  All 16 assignments of S,Z,C,P/V remain possible. An extra unknown
  on the fallthrough can be sound. Dropping B=1 at the header cannot.
* [MIPS](mips-guards.md) slot deletion and stale post-load cells test
  distinct obligations. An annulled slot has no required row. A delayed
  data write becomes unknown after the next ordinary read.
* [Guarded repeats](guarded-repeats.md) have a separate checker that
  requires complete correlated successor rows under the correct flags.
* [SH-2](guarded-paths.md) SETT, BT/S, CLRT transfers to the direct
  destination with T clear. An immutable big-endian longword of -1
  loaded by MOV.L has a false CMP/PL result.
* [ARM](guarded-image.md) CMP r0,#0 then STRNE r0,[r1,#4] has no
  access for r0=0. For r0=1 and r1=02000000h it writes exactly
  02000004h through 02000007h. AND with 5 on an unknown word can yield
  precisely 0, 1, 4 or 5.
* [MC68000 DBF](counted-branches.md) at D0=12340001h revisits the
  branch at 12340000h and exits with 1234ffffh.

## Proof and limits

[Lean](lean/Proofs/GuardCertificates.lean) supplies the local hypotheses
of the [invariant theorem](graph-certificates.md) for the byte loop and
a final store. The concrete step tests the decremented byte. From the
checker's acceptance it follows that each reachable store has permission.
[54 proposals and policies](lean/AnalysisInputs/GuardCertificates.lean)
exercise this verifier and the [Rust checker](compare/analysis/guard_certificates.rs).
Kani checks the sparse result test against the four possible subsets of
two arbitrary bit positions and an arbitrary closed interval.

The [checker](../crates/program-analysis/src/guarded/certificate.rs) uses
the typed structural graph, independent entry bindings, literal facts,
the CPU's local transfer and operand rules, bounded evaluation of register
expressions and the access policy. It checks [register inclusion](../crates/program-analysis/src/guarded/certificate/values.rs)
directly. It does not consume propagated register facts, queue order,
precomputed direction sets, or cached memory cases. The proof does not
cover a defect shared by the primitive CPU rules or the decoder.

[Negative cases](../crates/program-analysis/tests/guard_certificates.rs)
detected twelve changes to entry coverage, unknowns, status keys,
slot decisions, skipped paths, memory, value alternatives, literal
loads, submasks and flag domains. Taking only the first alternative
initially survived a two-visit loop. A three-visit loop with claimed
header values {1,3} requires the missing intermediate 2 on the backedge.
The altered checker accepted it and failed this regression.
