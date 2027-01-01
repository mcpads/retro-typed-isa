# Data bounds and alignment

[Static semantics](../../SEMANTICS.md) · [Memory guide](../../guides/memory.md#addresses-and-bounds) · [Memory operands](memory.md#resolved-memory-operands)

## Bounds of declared data objects

The optional `program_analysis::bounds` policy applies to any profile once
the caller maps addresses into one nonwrapping 32-bit byte space. Use
separate checks for distinct banks or allocations unless their mapping and
aliases are established. As with `ByteSpan`, these are consumer checks.
They leave the ISA protocol, storage relations and both coverage gates
unchanged.

Declare a `Table` from an independent layout using its start, nonzero
record count and record size in bytes. A single record can describe a
whole object. Select the declaration by the intended role of a reference.
Checking the pointer and count against that declaration requires an exact
match, even if another object of the same size would fit. A declaration
derived from the suspect pointer and count cannot establish this property.

Use `Table::records::<N>(&bytes)` to walk the exact image in either
direction. Each row gives its logical address and a borrowed array of N
bytes. The record stride includes padding. An incomplete row, extra bytes
or a different width fails before any row is returned. The CPU profile
still determines byte order, bus mapping and alignment.

Check a resolved access against its selected record, including the last
byte. A field over an inclusive index range must fit within each record
and meet the supplied alignment at every start. Its returned span includes
gaps. Both checks reject crossing a record boundary inside a larger table.
Use `check_disjoint` for allocations that must share no bytes. Declare
intentionally shared storage once and check each use against that storage.
The consumer establishes the mapping, allowed aliases, field widths,
index domain and any association between a reference and its declaration.

### Strided fields

For an exact set of transfers, [keep the progression](../../guides/memory.md#check-strided-fields)
including its original index domain. Invert each allowed byte interval
to the indices whose entire element fits. Merge those index intervals
and find the first missing index. For writes also find the first element
that intersects any protected byte. Apply the ordinary single-access
policy at the earliest failure. Adjacent byte permissions cannot combine
to authorize one element. Work scales with the number of declared
intervals even when all 32-bit indices are selected.

Two progressions first intersect at a start of one of their elements.
Within the other progression's extent a start is covered when its offset
modulo the other stride is below the other width. Count these hits in
successively smaller prefixes to locate the first one in each direction.
This calculation uses widened integer arithmetic. It assumes no particular
loop structure or number of iterations beyond the supplied domain.
See the [independent byte and permission checks](../../crates/program-analysis/tests/strided.rs).

## Data alignment at a known instruction

An aligned instruction can address misaligned data. The optional
`program_analysis::alignment` checks are consumer obligations for a
declared 32-bit address space. They do not change decoding, static
accesses, storage overlap, control flow, or either completeness gate.
In particular, no exception edge or guarantee of successful execution
follows from an alignment check.

For a resolved address use `check`. For a table use `check_indexed`
with inclusive indices, byte stride, access width and required
power-of-two alignment. The first selected address must be aligned.
For two or more consecutive indices the stride must also preserve the
alignment. The result is the inclusive [byte extent](registers.md#values-and-byte-ranges-on-checked-paths),
including gaps. Empty sets, zero widths or strides, invalid requirements,
arithmetic wrap and misalignment are errors. The caller proves the
alignment requirement and the mapping, ownership and bounds of the bytes.

`verify_arm_offset` uses the same `location_accesses` in the ARM and Thumb
states of ARM7TDMI and ARM946E-S. It accepts one unconditional scalar
transfer (1, 2 or 4 bytes) with a register base and no write-back. The
offset may be immediate, a register, or a register scaled by LSL. Supply
the selected register bank, exact address inputs and the alignment
required by the consumer. The field check also requires natural alignment,
so a rotated word access cannot certify an unaligned four-byte field.
For example, a frame-relative check can use
zero as the SP origin if the caller establishes the real frame's alignment
and nonwrapping extent. The result gives the direction and full byte span
in that coordinate system. It can be checked against an individual record.
An unknown bank, a missing value, a lost high bit in the scale, an address
wrap or an unsupported form fails the check. PC-relative literals still use
the profile's static references. This check makes no assumptions about
device handling of unaligned transfers.

`verify_sh2` and `verify_sh4` derive **ordinary data** operands from
the placed instruction's `location_accesses`. Supply exact pre-instruction
values for the named address registers, including the correct bank and
implicit R0. The checks require an encodable instruction in the supplied
profile and at least one memory access. They return the direction and
checked byte extent of each access. A missing input, unresolved bank,
unsupported access, or failing operand rejects the instruction. Use the
actual points, slot rules and register values at each site. A standalone
PC-relative load requires its ordinary PC base. These checks neither
propagate state nor read through pointers for the caller.

The SuperH rules use natural alignment for 1, 2 and 4 bytes, and for
SH-4's 8-byte register-pair transfers. Check pre-decrement at the
decremented address and post-increment at the old address. Two MAC
reads through the same register cover successive operands. Results are
an inventory, without an execution-order guarantee. Cache and store
queue operations and exception frames are outside this policy. In particular,
`verify_sh4` returns `Error::Unsupported` for TAS.B as well as MOVCA.L.
The locked byte pair alone cannot account for a possible 32-byte
[cache write-back](../profiles/superh.md#sh-4). To check only a known
scalar layout, use `alignment::check`. This gives no permission for a
cache write-back. See the
[SH-2 address error sources](https://www.renesas.com/en/document/mah/sh-2-sh7047-group-hardware-manual?r=1054726#page=105)
and
[SH-4 Software Manual, Data Address Error](https://www.renesas.com/en/document/mas/sh-4-software-manual?language=en#page=126).

For PSX, `verify_psx` uses natural alignment for ordinary integer and
COP2 transfers. Use the [merge rules](../profiles/mips.md#playstation-r3000a)
for LWL, LWR, SWL and SWR. These transfer between one and four bytes
within a word. The effective byte can occupy any lane.

There is no default alignment inferred from the size of an arbitrary
profile location. This applies to the byte-addressed and banked 8/16-bit
profiles, segmented x86 profiles, MC68000, TLCS-900/H and V810 as well
as ARM/Thumb, the MIPS family and PowerPC. Address spaces, update and
merge rules, aggregate transfers, and the required alignment vary by
profile and operation. These consumers can use the explicit layout check
once they have independently established the addresses and requirements.
The SuperH, [MC68000](../../crates/program-analysis/src/alignment/mc68000.rs)
and PSX adapters derive the alignment rule for supported instructions.
