# Private stack frames

[Static semantics](../../SEMANTICS.md) · [Usage](../../guides/frames.md) · [Function sets](calls.md)

## Common obligations

`frames` checks the exact instruction inventory of one routine. Inputs
use their original indices. Require disjoint encodings, full reachability
and a path to an approved return from each instruction. At joins the
depths must agree. Retain a register identity or saved value only when
every arrival agrees. An overlapping store destroys that save. Releasing
a slot forgets it, even if SP later returns to the same address. A load
recovers an identity only from a complete save of the matching width.

Every normal return must balance the private frame, recover the original
continuation and preserve each declared register. Every direct call must
have one declaration matching its input, full destination and return
convention. No duplicate or stale declarations are accepted. A call
forgets unlisted registers. Its summary assumes a normal return with
the original processor context, balanced SP and caller-owned bytes
intact. Check the actual callee and its external effects separately.

The caller supplies an aligned stack with sufficient space, no wrapping
and no overlap with code, other storage or asynchronous writes. Alignment
is a power of two at entry and before each call. The CPU minimum applies
after each step. `Proof::peak` includes outgoing hardware return records
and excludes the incoming record and callee-private storage. Independent
checks are needed for total nested costs, physical aliases, interrupts,
memory permissions and termination. Unsupported effects fail closed.

## Nested calls

Use [certified routines](../../guides/frames.md#bound-nested-calls) to
close the call assumptions of every supplied body. A routine retains its
checked byte spans, exact entry point, per-call depth and return record,
alignment, preservation and return convention. `Routine::local()` still
requires the declared callees. The combined check rejects overlapping
code, unknown targets, mismatched context, missing promises, recursion
and an empty set. ARM and Thumb may interwork within one CPU revision.

The callee's entry alignment must divide both the caller's alignment
and the live depth plus the record. Count each live frame and hardware
record once. Each body must fit its own stack limit including descendants.
The result gives the largest additional byte count on a structural path
from each entry. A witness lists suspended callers in order. Add the
last body's local peak to the live depths and records along this chain.

A call-free maximum has an empty chain. The caller supplies storage,
mappings, entry alignment and isolation as above. This bound excludes
asynchronous entry and the starting routine's incoming record.
Use [`check_output`](../../guides/installed-calls.md) on `Routine` or
`StackBounds` to check installation. The selected profile supplies both
the location-dependent encoding and its exact decode. A solver result
and a rechecked certificate both retain the locally certified code in
input order, including routines outside the peak chain.

See [the observation model](../../verification/nested-frames.md).

### Check a proposed bound

Export `let certificate = bounds.certificate();` or construct
`CallCertificate { claims }` with a `StackClaim { peak, rank }` for each
body in input order. Call `certificate.check(&routines)?` to obtain a
fresh `StackBounds`. The checker visits all locally certified calls
including smaller, repeated and disconnected ones. An overestimate also
fails. Ranks may change as long as they decrease along every call.
The checker reconstructs its own attaining chain and the list of code
bytes needed for storage checks. See [proof and limits](../../verification/call-certificates.md).

## Concrete stack storage

Given the result of `verify_calls`, call
`bounds.verify_storage(routine, sp, area, protected, windows)`. Select
the starting routine by its index and supply its architectural SP at the
first instruction, after any incoming record. Use the physical register
bank selected by that entry. Supply a `ByteSpan` allocation, a slice of
other reserved spans and [fixed storage windows](image.md#storage-aliases)
in bus coordinates.

The result separates `private` bytes, including live nested call records,
from the `incoming` return bytes and gives the architectural
`returned_sp`. An empty part is `None`. Both parts must fit the allocation,
including unused bytes within the peak. For example, a Z80 routine at
SP = $8000 with a six-byte peak needs $7FFA…$7FFF for itself and its
callees, plus $8000…$8001 for its own incoming PC. RET leaves SP = $8002.

Require the promised alignment and reject wrapping of SP even after the
last push or return. MC68000 checks storage and wrap on the 24-bit bus
and returns the full A7. W65C816 S points to the next free byte in bank
zero, restricted to page one in emulation mode. ARM and Thumb have no
implicit return record on the stack.

Map all reserved stack bytes, all supplied code and every protected byte.
No stack byte may alias another, any instruction or any protected byte.
Code bytes must have distinct identities too. Unused space outside the
reservation needs no mapping. The caller establishes the actual SP,
incoming return contents, access permissions and absence of external
writes. See [boundary cases](../../crates/program-analysis/tests/stack_storage.rs)
and [the byte specification](../../verification/stack-storage.md).

## ARM7TDMI and ARM946E-S

Use a known processor mode and one state per body. The mode selects
the physical SP and LR. Preservable registers are R0 through R12 and
LR. Supply a valid incoming interworking link for the declared caller
state. BL and immediate BLX replace LR before applying the summary.
The target includes its execution state. Its declared return state must
be the calling instruction's state.

An unconditional BX must use the original link, possibly through another
register. An ordinary MOV into PC retains the current state. ARM7TDMI
LDR, LDM and Thumb POP into PC also keep the current state. ARM946E-S
uses the loaded link's state bit. See ARM DDI 0100I A4.1.8–10,
A4.1.20, A4.1.23 and A7.1.49.

Supported saves include full-descending STMDB/LDMIA with writeback,
Thumb PUSH/POP, selected SP-relative word transfers and immediate SP
adjustments. Minimum alignment is four bytes. Conditional stack updates,
unmodeled stores, register-indirect calls, status restores and unknown
banks are outside the proof.

## MC68000

Supply a known privilege mode selecting A7 and a valid four-byte RTS
record at entry. Direct JSR and BSR require a matching target and
privilege and count four outgoing bytes. Check instruction placement and
direct callee exclusion on the 24-bit bus. Address mirrors beyond this
projection remain a caller obligation. Unsupported transfers, including
exception returns, are rejected.

The convention tracks D0–D7 and A0–A6. A7 is implicit and even at each
step. MOVE.B with predecrement or postincrement of A7 steps by two.
Only a complete longword can recover an arbitrary register identity.
[MOVE.B/W/L and MOVEA.W/L](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=220)
with an immediate source can overwrite a tracked register. A byte or
word replacement loses the full Dn identity. MOVEA.W sign extends to the
whole An. A constant push reserves space without saving an entry value.
Setting A7 to a constant or accessing unrelated data memory fails the
ordinary frame check. See the [preservation tests](../../crates/program-analysis/tests/m68000_frames.rs).

[MOVEM predecrement](movem.md) writes from A7 toward D0. Postincrement reads in
the other direction and leaves the updated base in A7 even if A7 is
selected. Word loads sign extend. LINK with a nonpositive displacement
establishes a frame pointer. A complete longword save can preserve
the frame pointer itself across a call or nested LINK. UNLK needs
that exact pointer and a complete live stack slot. See M68000PRM sections 2.2 and 4.

### Absolute data in an MC68000 leaf

Use [`frames::m68000::verify_leaf_with_memory`](../../crates/program-analysis/examples/checked_m68000_leaf.rs)
for a call-free routine. It adds MOVE from an immediate or register to
an absolute word or long address, and MOVE or MOVEA from such an address
to D0–D7 or A0–A6. Each load discards the destination's identity. The
ordinary frame rules still govern stack pushes, pops and calls. Keep
`Contract::calls` empty. An indirect data address, two data operands
or a load into A7 cannot use this extension.

In `MemoryPlacement`, supply the full entry A7. Use **bus addresses**
for the stack allocation, data policy and [storage windows](image.md#storage-aliases).
An absolute short address is sign extended before projection. Require
an even address for a word or longword and one nonwrapping interval on
the 24-bit bus. Every external access must fit a single permission of
the correct direction. Include storage identities for all accessed
bytes, the entire code, protected ranges, peak private stack and the
incoming four-byte record. Even a leaf with zero peak needs that record.

No external read or write may touch code or reserved stack. Writes and
the stack must also miss protected bytes. The check includes aliases
through different windows. The caller establishes that these identities
hold throughout the body, including across device writes. The result
lists input indices and data accesses in inventory order. It establishes
no device behavior, data values or sequence of runtime events and cannot
serve as a nested-call certificate. See the [comparison model](../../verification/contracts.md#mc68000-leaf-storage).

## W65C816

Select the encoder and semantics at every full point using
[point-based profiles](flow.md#entry-propagation-and-liveness). REP and
SEP can change M and X independently. All arrivals at an instruction
must agree. The entry selects the preserved view of the accumulator and
each index. Direct page and data bank also have entry identities.
A pull recovers an identity only from the same saved register and the
complete entry width. Clearing an index high byte loses a wide identity.
An unknown width, PLP, XCE, RTI or unmodeled memory effect fails.

An ordinary JSR record holds two bytes, a JSL record three. Declare the
matching return convention for each callee. RTS also requires the entry
program bank. RTL restores it from the incoming record. All returns must
have the entry emulation state and M/X widths. The stack must fit without
wrapping in the native 16-bit space or emulation page one, including the
incoming and outgoing records. Check the actual S with
[`verify_storage`](#concrete-stack-storage). See WDC W65C816S
table 5-5 and sections 2.7 and 7.8.3.

## Z80

Require an intact incoming two-byte RET record. CALL and RST each
contribute two bytes at the outgoing site. PUSH stores the low byte
at the new SP and the high byte at SP+1. POP and EX (SP) require
two private bytes. INC SP and DEC SP release or reserve a single byte.

Track the physical main, alternate and IX/IY bytes. EXX exchanges only
BC, DE and HL with their counterparts. EX AF,AF′ exchanges A and F.
A write to a flag can invalidate the F identity. Register copies and
exchanges preserve the corresponding sources. Reject unmodeled memory,
port and SP effects, conditional calls or returns, and interrupt returns.
See Zilog UM008011-0816, pages 115–130 and 281–293.
