# Physical store aliases across calls

[Public contract](../reference/analysis/call-obligations.md#map-all-stores) · [Contract comparisons](contracts.md)

## Independent model

[CallAliases](lean/Proofs/CallAliases.lean) assumes a ranked graph, a valid
stack declaration and all local non-frame writes, including delay slots.
It quantifies over reachable functions, possible starting addresses and
individual bytes. It compares storage identities with every fixed byte,
stack byte and additional protection. The tracked store exception is
limited to its own address and word. The two no-write results additionally
forbid even a transient hit to the selected word.

The Rust check uses intervals split at storage windows. Its ranges can
cover more bytes than one execution. Neither the completeness of local
ISA effects nor the accuracy of a supplied memory map follows from the
graph proof.

## Comparisons and controls

The [215 cases](lean/ContractInputs/CallAliases.lean) and
[PSX receiver](compare/contracts/call_aliases.rs) use eleven program
shapes. Each row requests physical separation, then separately protects
`0x700` and `0x500` from every store. Of the 137 placements passing
separation, 126 pass the first no-write check and 118 the second.

In the return-slot control a store at `0x1700` has a logical disjointness
permit. Map it to `0x700` or `0x703` and the storage check must fail.
`0x704` is clear. Vary the space ID, omit a mapping and place a detached
definition at a possible destination. An open body cannot discharge
this obligation through its return contract.

[Integration tests](../crates/program-analysis/tests/call_aliases.rs)
also exercise Allegrex, SH-2 and all four primary SH-4 PR/SZ profiles.
A loop that enlarges the store's upper bound tests whether a later
observation can be lost. Kani compares [word merge lanes](../crates/program-analysis/src/calls/architecture.rs)
with the selected bytes and [overlapping observations](../crates/program-analysis/src/calls/aliases.rs)
with membership in the union for an arbitrary probe.
