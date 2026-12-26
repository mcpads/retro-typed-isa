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
