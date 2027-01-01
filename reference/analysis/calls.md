# Functions, regions and callbacks

[Static semantics](../../SEMANTICS.md) · [Call guide](../../guides/calls.md#calls-and-stack-frames) · [Guarded callbacks](../../guides/dispatch.md#callbacks-and-jump-tables) · [Object fields](fields.md#object-field-reads)

## Function contracts across calls

The optional `program_analysis::calls` checks are consumers of the closed
path and register analyses. They check a supplied collection of functions
as one unit. A declaration gives an entry, parameter bounds, preserved
registers, return facts and writable incoming stack bytes. A definition
also supplies its entire typed body. No summary is certified until **all**
definitions, call sites and dependencies pass. External declarations are
assumptions, identified separately even if they have identical contracts.
For a chosen definition, reachability includes the entry, its transitive
callees and the assumptions they use. It stops at each external entry.
Other supplied definitions and unused assumptions cannot inflate this scope.

See [VR4300 and R5900](wide-calls.md) for `calls::wide`. The word-oriented
rules below apply to the PSX, Allegrex and SuperH interfaces.

[Installation](../../guides/installed-calls.md) is a separate obligation
on the original graph. It covers the entire input inventory, independent
of a chosen entry or reachable subset. It does not establish external
contracts or immutability during execution.

### Calling conventions and literal words

The PSX and Allegrex conventions use R29 as SP, JAL or JALR linking R31 and JR through
R31. The SH-2 and SH-4 conventions use R15 as SP, BSR or JSR and RTS
through PR. All require a word-aligned stack, an explicit call alignment
and normally completing instructions. The generic profile
facts still classify JR as an indirect transfer. An unresolved call, tail
jump, conditional call, recursive component, missing target, overlapping
inventory or jump into a different function cannot certify a return.
For each concrete register-indirect site the value analysis must prove
its exact destination at the owner. Open interfaces require the additional
[callback guards](#guarded-callbacks). Each policy can take aligned
immutable words separately from executable code. SH-2 and SH-4 use the
same PC-relative literal rules as the register analysis. PSX reads a little-endian word
only with LW at a proven absolute address, still subject to load delay.
Reject a known store overlap with these words. The caller establishes
the supplied bytes, immutability and disjointness through all aliases
and external effects. The ordinary graph and liveness still stop at calls.

The scalar Allegrex convention requires inactive VFPU prefixes and
integer instructions throughout. It excludes conditional links, LL/SC,
CACHE, coprocessor and vector instructions. The slot follows the same
scalar restrictions. [Allegrex link instructions](../profiles/mips.md#allegrex)
protect R31 against a slot write. A JALR slot must also leave the source
GPR alone. JR samples its target before its slot. A word loaded on
Allegrex is available to the next instruction. Use
`verify_allegrex_with_words` for writable word contracts or little-endian
LW literals and `verify_allegrex_region` for caller fragments. The caller
supplies the alignment, volatile registers and argument area as for PSX.

The SH-4 policy `verify_sh4_with_literals` takes explicit FPSCR precision
and transfer size. It requires the same profile and primary general and
floating-point banks throughout, including every slot and assumed return.
It supports R15 word frames, PR and general register saves, and single-lane
FMOV pushes and pops. The store predicate covers other writes. An
external function must honor all supplied register and stack guarantees.

### Local jumps and external continuations

`Function::with_local_jumps` gives exact owner and destination addresses
for non-linking JR through a register other than R31 or JMP through a
general register. The register is sampled before the slot. The slot can
reuse it. The destination belongs to the same body. An explicit
`with_exit_jumps` site instead leaves the inventory at a specified aligned
continuation outside every declared body, entry, literal and tracked word.
It must restore SP and the incoming link and establish its output contract
after its slot. A body with such an exit cannot serve as a returning
callee. The caller must justify the external continuation and its required
state. General tail-call summaries remain unsupported.

### Call slots, returns and joins

The call slot must leave the architectural link pointing at the return
site and establish every input bound. Verify each body with fresh entry
identities and its declared input ranges. A return must use the incoming
link **before** its slot, with SP balanced, registers restored and output
claims established **after** it. Pending results cannot cross either
boundary. At an internal join keep the union of possibly pending loads
and require the next instruction to avoid every such register except
where a PSX merge input has a proved bypass on every affected edge.
This relaxation is local to function contracts. The single-routine
readiness and value checks still require identical pending locations.
Only architectural constants, SP, declared preservation and
declared outputs survive a call. Substitute entry-relative outputs using
the callee's actual inputs at the end of the slot, simultaneously. Numeric
joins round outwards to a finite set of bounds from the contracts. Unequal
symbolic values become unknown. No bound removes a branch.

### Bounds and cursor relations

In the PSX function policy an immediate less-than test or an unsigned
comparison with a proved constant register followed directly
by a branch on a nonzero result can bound the tested unsigned value on
the taken edge. A signed comparison additionally requires the entire
incoming interval to be nonnegative. Distinct operands, an unchanged
source through the branch slot and distinct destinations are required.
The comparison limit supplies a finite join landmark. This uses existing
PSX value and control facts. No other profile inherits this comparison
rule. All profiles keep the same instruction and completeness gates.

Both function conventions accept optional (cursor, index, stride)
queries for word registers. This is a request to track an affine relation,
never a bound supplied by the caller. Infer the intercept from simultaneous
constants and track the difference between the cursor and the scaled index
modulo the register width. Only known increments, unchanged registers and
agreement at joins retain this relation. Drop it on unmodeled changes.
An unsigned interval follows only when the corresponding products and
sums fit. Keep index registers independent of all selected cursors to
preserve finite widening. The consumer must still check the entire access
width and any allocation boundaries.

### Stack ownership and peak depth

Track private saved words by signed offset from entry SP. Only recognized
stack adjustments and aligned accesses inside the live frame or declared
incoming area are admissible. On SH-2 and primary-bank SH-4, plain
and displaced MOV.L loads and stores can use R15 or a register whose
offset from entry SP is known. For example, after a 32-byte frame is
copied to R14, displacements of 32 and 36 bytes require 4 and 8 bytes
of incoming arguments respectively, absent explicit output slots.
Later pushes move the live lower bound without moving R14. The frame
pointer can also restore SP within the live frame. An indexed access
through a known stack alias stays unresolved and cannot be authorized
by the external store callback. The [SH-2 stack tests](../../crates/program-analysis/tests/sh2_stack.rs)
exercise both bases with only [`sh2-core`](policies.md#choosing-features) enabled.

Partial writes invalidate an entire
saved word. Dropping a frame, lending an outgoing argument area or exposing
scratch to a callee discards the affected facts. Incoming argument bytes
are never evidence of a private save. A separate, explicitly declared
output word can hold a register saved on behalf of the caller. It is
outside the incoming argument area and starts unknown. Every return must
leave the exact entry value there. The caller must own that entire word
in its live frame and substitutes the register value at callee entry.
No intervening bytes are implicitly lent. Stack depths must agree at joins.
The checked peak includes each caller's live frame at that call plus its
callee's peak. A reachable external assumption precludes an unconditional
bound. Use [explicit budgets, peak certificates and storage placement](call-obligations.md)
to check a limit conditional on every reachable open dependency.

The consumer establishes valid, disjoint code and stack placement, entry
alignment, stable data and all aliases, including pointers passed into
callees. It must explicitly admit other stores as disjoint from protected
words and account for any exposed scratch. The checks do not infer
arbitrary memory contents, certify an external implementation, establish
termination or model asynchronous interference.

### Scope of the function checks

Selected PSX comparisons yield at most one, and unsigned byte and
halfword loads provide width bounds once ready. The
[call composition test](../../crates/program-analysis/tests/call_closure.rs)
enumerates 2,916 combinations of leaf results, interface limits, saved
link positions and writable argument areas. It independently checks
inclusion of every declared output in the next function's input domain
and disjointness of the link from all writable bytes.

These policies use word register models and explicit slot checks.
For a single ARM, Thumb, MC68000, W65C816 or Z80 routine with
independent callee assumptions see [private stack frames](frames.md).

## Register operands across calls in a region

For register-indirect calls, reusable definitions or a region ending
at a call, see [values across checked calls](call-regions.md).

The policies for PSX R3000A, Allegrex, SH-2 and the four SH-4 PR/SZ
profiles can check a region and all of its callees in one proof. This
lets a consumer check a prefix of an interrupt routine without giving
that prefix a subroutine return contract. The region starts with fresh
register identities and aligned SP. It must reach its declared ordinary
continuation with balanced SP and no pending result. It cannot be used
as a callee. All callees must have definitions. Their existing call,
stack, store, literal, preservation and return obligations still apply.
The continuation is separate from the supplied bodies and literals.

The proof reports register operands by instruction address. Use
`RegionProof::inputs(site)` for register and stack inputs to calls
in the caller. Use the address of the linked instruction.
A register read sees the joined value before the instruction. Unread
locations have no value in that observation. This excludes unavailable
pending results on PSX. A call samples the target at the owner, applies
the callee contract after the slot and resumes only at the exact return
site. Other incoming paths to that site join independently. The facts
are conditional on normal completion from the stated entry. Starting
at a different entry needs its own proof. No names or assumed return
edges provide register values.

## Writable words and guarded callbacks

The optional word policy extends the [function contracts](#function-contracts-across-calls).
It operates on an explicit finite set of aligned, disjoint four-byte
locations outside code and literal pools. A word starts as its own
symbolic entry value. The policy imports no initial bytes from an image.
It can distinguish a constant, an incoming register, an incoming word
and a value captured at a named call. Unknown values establish no equality.
At joins retain a source only on agreement. A whole-word exchange can
return the old word and install an argument in its return slot. Substitute
all outputs from a single pre-call state, taken **after** the calling
slot. Unspecified word effects forget the value, including at external
and callback boundaries. Verify the declared effects at every return of
each definition. As with register contracts, an external effect is an
assumption. A capture names the pre-call word returned by an exchange.
Revisiting its site must invalidate old copies before creating a new
identity. Stack copies follow the existing ownership and scratch rules.

Use `WordProof::inputs(site)` with the address of the call instruction.
Even an empty writable word list enables input observations.
`Inputs::stack_word(offset)` takes a byte offset from the **post-slot**
stack pointer. It returns a value and an optional exact origin for each
aligned word inside `Inputs::stack_arguments()`. Invalid offsets have no
observation. A valid word with no surviving write has an unknown value
and no origin. A later register change cannot alter a saved word.
Neither an incoming argument nor a status save proves a data value.
These observations precede the loss of the outgoing argument and scratch
areas. See the [examples with partial stores and repeated calls](../../crates/program-analysis/tests/word_literals.rs).

Exact, unconditional LW/SW on PSX or Allegrex and register-indirect
MOV.L on SH-2 can transfer word identities. SH-4 also admits GPR MOV.L
using direct register indirection, displacement or R0 indexing with a
known address. See [the SH-4 listing](../../crates/program-analysis/tests/sh4_words.rs).
Use [tracked store sites](call-obligations.md#check-writes-during-the-call)
when even a temporary write is forbidden. Reject overlapping partial,
ambiguous or unsupported writes. When a numeric address interval crosses
the end of the address space, conservatively include every word in the
possible overlap check. An unresolved store needs an explicit
disjointness assertion from the consumer. Physical aliases, memory
placement, interference from other execution contexts and reentrancy
remain consumer obligations. A lost source cannot certify a target.

### Guarded callbacks

A guarded callback is a separate, open edge. Require a load from the
declared word and a zero test on that very register on all incoming
paths. PSX and Allegrex use BEQ against zero. Allegrex excludes BEQL
from this guard. SH-2 and SH-4 use TST of a register with itself immediately
followed by BT or BT/S. Only the nonzero fallthrough can
carry the guard, after any mandatory slot. No source overwrite, word
replacement, call or bypass may intervene. Check the register before
the indirect call slot and the interface after it. Both branch arms
remain in the graph. A known nonzero address at a detour entry, inside the current routine,
inside a declared data word or at an invalid instruction alignment
contradicts the assumed external interface. Separate checks of other
routines do not identify them as implementations of the interface.
Record the site, word and caller depth separately
from calls with a known callee. Any such edge requires an explicit
budget for a conditional bound. A concrete call through a writable word still requires proof of
its **exact** value under the ordinary indirect call policy.

Use `verify_psx_with_words`, `verify_allegrex_with_words`,
`verify_sh2_with_words` or `verify_sh4_with_words` with the corresponding profile. The
[Allegrex listing](../../crates/program-analysis/tests/allegrex_calls.rs)
checks both operand orders of BEQ, a clobber in its slot and the argument
supplied by the call slot. The caller still owns writers outside the
inventory and the behavior of each external implementation.
