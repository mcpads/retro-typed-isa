# Conditional paths with register counters

## Independent obligations

Use the visible value on arrival to decide which edge carries each
updated register. A single branch can have both outcomes, even with
the same status bits. Take the union of feasible outcomes. A missing
counter value admits both outcomes when the flags alone cannot decide.
A conditional stack operation still has the ordinary opaque boundary.

| Source | Decision and observed update |
| --- | --- |
| [Motorola M68000PRM §4 Bcc and DBcc](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=194) | Test the incoming CCR. A true DBcc predicate exits with Dn unchanged. Otherwise decrement the low word and exit exactly on underflow. Preserve the upper word and CCR. |
| [Zilog UM008011-0816 jump and call groups](https://www.shop-tes.com/content/Reference/Z80%20CPU%20User%20Manual%20%28UM008011-0816%29.pdf#page=292) | JP and JR test the specified bit. DJNZ decrements B before testing it, including zero to 255. No flags change. Only taken conditional calls and returns access the two stack bytes. |
| [RGBDS gbz80(7)](https://rgbds.gbdev.io/assets/files/gbz80.7-299012a18f4179fc7cfe1d8a0fffb216.pdf) | Test Z and C independently. CP sets Z on equality and C on unsigned borrow. Increment and decrement update Z without changing C. The four accumulator rotates clear Z even when their result is zero. CALL and RET use the stack only when taken. |

For inputs 1 and 2 at DJNZ the fallthrough must carry B=0 and
the branch must carry B=1. For DBF with inputs $12340000 and
$12340001 the respective outputs are $1234ffff on fallthrough and
$12340000 on the branch. Neither example can be checked solely by
examining the joined register set after the instruction.

## Evidence and limits

[Lean](lean/Proofs/CountedBranches.lean) proves both decrement rules,
preservation of the high word, and exact projection onto either edge
of a list of possible counters. [Inputs](lean/AnalysisInputs/CountedBranches.lean)
and the [Rust comparison](compare/analysis/counted_branches.rs) check
136 cases through the decoders, including NZ, Z, NC, C on both byte CPUs,
P/V and S on Z80, and a denied store on the sequential edge. CP uses
the independently defined signed difference and unsigned order in
[PartialFlags](lean/Proofs/PartialFlags.lean).

Kani checks the DBEQ decision and the three register views, the DJNZ
decision and byte update, and SM83 CP immediate followed by each selector.
[Loop and stack tests](../crates/program-analysis/tests/guarded_counters.rs)
challenge the propagation separately. Local negative controls changed
branch timing, merged the two outcomes, exchanged flag positions,
ignored the predicate, dropped the upper word, decremented on a true
predicate, changed underflow, confused accumulator and CB rotates,
lost INC wrap, or guessed an unknown comparison. Each caused an
observable mismatch. The symbolic checks cover local decisions and
updates. They do not prove the full graph builder or the CPU decoders.
