# MC68000 dispatch through a local call graph

[Indexed lookup](dispatch.md#mc68000-indexed-longwords) · [Frame contracts](frames.md#mc68000) · [Worked example](../../crates/program-analysis/examples/checked_m68000_dispatch_calls.rs)

## Choose the endpoint

| Last verified step | API | Evidence |
| --- | --- | --- |
| Indexed load | `M68000WordTable::verify` | Exact read address and width for each admitted ID |
| JMP | [`verify_prefix`](../../crates/program-analysis/src/dispatch/mc68000/calls/prefix.rs) | Ordered logical targets, code and table bus extents, register demand at entry |
| Root returns | `verify_calls` | The same prefix plus closed routines, register contracts and stack reservations |

Call `verify_prefix(code, bytes, expected, privilege)` with a known mode.
The result keeps each 32-bit destination even when two addresses share
a bus location. Use `live_in(mask)` for the demand supplied at the JMP
destination. The caller still owns target entry, bus mapping, separation
and any continuation. `M68000Dispatch::prefix()` returns the evidence
used to close the call graph.

## Selector and destinations

Use [`M68000WordTable::verify_calls`](../../crates/program-analysis/src/dispatch/mc68000/calls.rs)
when the loaded longword names a local routine. The caller establishes
that the unsigned low word of the index register is in `0..entries` on
entry. The high word is unrestricted. The check covers 1 to 8192 rows
and supplies no behavior for out-of-range IDs.

The selector contains four consecutive instructions. The first two can
appear in either order.

1. `LSL.W #count,Dn` shifts the low word.
2. `MOVEA.L #base,An` installs the base address.
3. `MOVEA.L d8(An,Dn.W),Am` loads the longword.
4. `JMP (Am)` jumps through the loaded register without pushing a record.

The [three-instruction check](../../crates/program-analysis/src/dispatch/mc68000.rs)
establishes the actual aligned four-byte read at `table + 4 * id` for
each ID. It uses the encoded count, signed word index and displacement.
An and Am can be the same register. Neither may be A7. The selector
and the table must each fit without crossing the 24-bit bus boundary.
See the [MC68000 profile](../profiles/m68000.md) and Motorola
[M68000PRM](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf)
sections 2.2 and 4.

Supply exactly four immutable bytes in big-endian order and one
independently expected logical PC per row. Each decoded longword must
equal the expected **32-bit** PC. The PC and declared privilege must
identify an exact routine entry. Sharing a bus address is insufficient.
Repeated targets are legal. `cases()` retains row order and `routine(id)`
returns the original routine index. Queries for absent IDs return `None`.

## Local calls and preservation

Each `M68000Routine` gives an entry point, a typed instruction inventory
and a `frames::Contract`. Call indices refer to that body's original input
order. [Frame certification](frames.md#mc68000) checks every reachable
instruction, call site and normal return. It rejects unused instructions,
unresolved jumps, unsupported data accesses and paths without a route to
RTS. The selector's table read and the supported frame and return-record
accesses are the only data accesses admitted by this policy.

[`frames::verify_calls`](frames.md#nested-calls) matches every direct BSR
and JSR to a supplied body. It checks the target context, alignment,
preservation and nested stack cost. Calls must be acyclic. Every routine
must be selected or transitively called from some selected routine.
A loop within a body may have an exit. Termination remains unproved.

List required entry identities once in `M68000DispatchContract::preserves`.
Each must be a D0–D7 or A0–A6 register untouched by the selector and
explicitly guaranteed by every selected root. This excludes Dn even
though the shift writes only its low word. Inside a routine, checked saves
and restores can reestablish an identity. A7 follows the stack contract.

## Stack and storage

Select user or supervisor mode explicitly. Supply A7 as it stands on
entry to the selector, pointing at a valid four-byte RTS record.
`peak(id)` counts additional live bytes, including nested four-byte return
records. `reservation(id)` reports private bytes, the incoming record
and the full returned A7. In the example, ID 0 uses eight extra bytes
for one BSR and one longword save. ID 1 returns with zero extra bytes.

Every root must accept the same entry A7 at its own alignment. For bus
SP `p` and peak `k`, the private interval is `[p-k, p)` and the incoming
record is `[p, p+4)`. The largest peak therefore contains all smaller
reservations. [The storage check](../../crates/program-analysis/src/dispatch/mc68000/calls/storage.rs)
uses [`StackBounds::verify_storage`](frames.md#concrete-stack-storage)
on that maximum and keeps each root's own peak. Neither SP nor the
return adjustment may wrap.

Declare `area`, `protected` and [storage windows](image.md#storage-aliases)
in bus coordinates. Cover every selector, body, table, used stack and
protected byte. The selector, bodies, table and stack must occupy distinct
storage, including across split windows and mirrors. Protected ranges may
cover fixed bytes or each other and must stay disjoint from the stack.
In stack diagnostics, the selector and table follow the explicit protected
ranges, in that order.

## Register inputs

[`inputs(id)`](../../crates/program-analysis/src/dispatch/mc68000/calls/demand.rs)
reports possible incoming general-register reads at selector entry.
`live_in(id, mask)` additionally accounts for the caller's register uses
after the selected root returns. Use the ordinary `RegisterMask` order,
D0–D7 followed by A0–A7. The result covers whole registers, including the
active A7. It makes no claim about CCR bits or memory contents.

The analysis follows every structural branch and joins incoming values
that can still reach each instruction. Only a definite whole-register
write removes an incoming value. A read by the same instruction still
counts. At a direct call every register is conservatively required, even
a preserved register. Later demands cannot add any incoming value at
that site. Consequently the example's calling row needs every register
except the overwritten A0 and A1, while the leaf row needs D0 and A7.

The caller owns the ID precondition, installed bytes, incoming return
contents, memory permissions, stable mapping and exclusion of unmodeled
entries, faults and external interference. The [behavioral tests](../../crates/program-analysis/tests/m68000_dispatch_calls.rs)
exercise separate failures of lookup, entry matching, calls, placement
and liveness. This local proof leaves ordinary indirect flow unchanged.
