# Inline replacement and call hooks

Run `verification/check.sh hooks` and, after [setup](README.md#run-the-checks),
`verification/check.sh kani hooks`. The [contract](../reference/hooks.md)
assumes complete caller inventories and stable code, data and alias maps.
The [comparison driver](compare/hooks/main.rs) builds public requests
from fixed instruction bytes and typed operands.

## Single entry and references

[Replacement](lean/Proofs/Replacement.lean) characterizes permitted
entries, disjoint physical windows, ordered references and byte grants
for arbitrary lists. An incoming point at an alias of the first byte
still needs the exact entry context. A longer reference or a larger
exclusion cannot remove a known overlap.

- [Inline cases](lean/HookInputs/Inline.lean) use the
  [public checker](compare/hooks/inline.rs) with a four-byte Z80 site
  under a two-window mirror. They include JP, CALL, explicit entries,
  a two-byte load at each boundary in both inventories, all pairs of
  two three-byte cells and protected A, B and C subsets. A cell names
  no reference, a read, a write, a different width or a different
  target. V30 varies the interrupt state. SH-2 supplies a delayed edge.
- [Kani](../crates/checked-replacement/src/proofs.rs) checks the retained
  edge predicate for every edge kind with symbolic offset, context,
  address, source delay and profile loss. Reference lists of length zero
  through three have symbolic targets, widths, directions and occurrence.
  Instruction indices can differ.

## Permissions and replay

[Replay](lean/Proofs/Replay.lean) proves that the modeled schedule
has the required event at every index, including the two delay slots
when present, every padding step and a single final resume. For arbitrary
lists of byte sequences, the body projection used by the comparison
produces all payload bytes followed by all displaced bytes. The displaced
indices occur once each in order even if the bytes repeat. It derives
the resume address from transfer, slot, restore and whole padding sizes.
The padding criterion works in both directions, including zero spare bytes.
It proves preservation of the return and saved link when the body leaves
both registers intact. A full kill before the first possible read is
necessary and sufficient for the modeled unsaved dead input.

- [Policy cases](lean/HookInputs/Policy.lean) exercise [permissions](compare/hooks/policy.rs).
  W65C816 uses all read and write subsets of four bytes with a word store
  and a word load. Repeat through mirrors. Vary byte order, stack grants,
  aliases of the site, body, known code and resume. V30 uses the 27
  three-operation sequences of NOP, MOV AX and CMP AL with seven save
  sequences, three output and protection choices each, and six budgets.
- [Route cases](lean/HookInputs/Route.lean) compare both [emitted programs](compare/hooks/route.rs)
  byte for byte. They check displaced spans, continuation index, stack
  peak, resume and body capacity at and one below the required length.
  Include near V30 calls, all four native W65C816 widths across banks,
  SH-2 BRA or BSR, and PSX J, JAL and cross-region JALR with a signed
  low half. Delayed forms vary one to seven displaced instructions,
  payload presence and link permissions.
- [Additional cases](lean/HookInputs/Edges.lean) check both [code windows](compare/hooks/edges.rs)
  with V30 entries and retained calls. Link, target, stack and save
  registers are tried as sources and destinations in payload and replay.
  For SH-2 MOV.W, MOV.L and MOVA, independently search all 256 fields
  at the new PC for a match under the [forward definitions](lean/Proofs/Literal.lean).
  The displacement is unique for a fixed operation, aligned PC and target.
  The inputs cover all old fields, three sources and seven destinations.
- [Kani](../crates/checked-trampoline/src/proofs.rs) checks V30 near
  displacement with arbitrary segment, offset and interrupt states,
  native M16/X16 long linkage and advance, ordered two-byte mapping
  with zero through three supplied locations, both scratch save/restore
  pairs and SH-2 literal rebasing at any even pair of PCs.
  [Transfer checks](../crates/checked-trampoline/src/transfer/proofs.rs)
  cover unconditional slot position and padding at widths 1, 2 and 4.

The symbolic checks cover individual Rust operations. The finite public
comparisons include construction, admission and assembly. Neither establishes
runtime register or memory values, unreported aliases or callers, equivalence
of the changed algorithm, interrupt behavior or the final image.

## Instruction sources

Use the [Zilog Z80 manual](https://www.zilog.com/docs/z80/um0080.pdf)
for LD, JP and CALL, the [NEC V series instruction manual](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=62)
for CALL, RET, MOV, CMP and stack operations, and
[W65C816S Table 5-5](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf)
for JSL, RTL, load, store, push and pull. For delayed transfers see
the [SH-1/SH-2/SH-DSP manual](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=120)
and [IDT R30xx software manual, chapter 2](https://www.eit.lth.se/fileadmin/eit/courses/datablad/Processors/MIPS_Soft.pdf#page=24).
