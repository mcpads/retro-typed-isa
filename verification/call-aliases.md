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

## Stores in SuperH and Allegrex slots

[StoreProfiles](lean/Proofs/StoreProfiles.lean) defines the individual
bytes selected by a decoded store. A pre-decrement ends below the old
register. A paired FMOV covers two words. Little-endian SWL and SWR select
opposite sides of the aligned word. The sources are the
[SH-2 instruction descriptions](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=212),
[SH-4 FMOV](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=305)
and [MIPS32 volume II, pp. 211–214](https://courses.cs.washington.edu/courses/cse378/resources/mips32v2.pdf#page=219).

The [input model](lean/ContractInputs/StoreProfiles.lean) connects that
relation to the graph and protection rule. The [Rust comparison](compare/contracts/store_profiles.rs)
takes 8 SH-2 forms, 10/10/10/8 SH-4 forms in PR/SZ order 00/01/10/11
and 11 Allegrex forms. PR=SZ=1 excludes floating transfers. Each form
appears in a return slot, in a callee, in a call slot and in a detached
function. For each of the 228 rows, compare the owner, PC and byte range
when present. Redirect each of 26 byte positions in six ways, including
an unmapped byte and an equal offset in another space. Of 35,568 storage
checks, 2,366 fail. The other space never conflicts.

The fixture assumes aligned arguments and normal completion in the
declared banks. It examines address and ownership. It does not establish
register payloads, binary decoding or behavior on a hardware exception.
