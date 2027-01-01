# Register definitions and values

[Static semantics](../../SEMANTICS.md) · [Routine guide](../../guides/analysis.md#control-flow-and-registers) · [Liveness](flow.md#entry-propagation-and-liveness) · [Memory operands](memory.md#resolved-memory-operands)

## Register analysis

The [program-analysis consumer](../../crates/program-analysis/src/lib.rs) computes
constants and reaching definitions from one independent entry for each
[enabled profile](../../guides/setup.md#choose-a-profile-type).
See [additional register views](../../guides/operand-profiles.md) for
bank selection, wide registers and explicit descriptor caches.
Supply exact instruction starts, matching decode context, a list of distinct tracked
registers or flags, and no pending input. Include every source register
needed for folding. All reachable instructions must encode. The consumer
uses the graph's slot policy and excludes SH-2 PC-relative
operands in slots.

`RegisterAnalysis::before` returns the definitions visible at a read.
`after` gives the value leaving that instruction, before any successor
join. This keeps values on different arms inspectable even when they
disagree at the join. A fresh delayed write is still pending there.
A call only has its own architectural effects.
`Definition::Entry` denotes the original value and `Write(i)` identifies
a writer by graph index. At a join, the definition sets are combined and
a constant survives only when all incoming paths agree. A partial,
conditional or uncertain write can keep earlier origins. Unmodeled writes
lose their known value. The worklist follows all branches to a fixed point.
`uses` finds possible readers for one definition, including overlapping
reads. An untracked register or nonexistent definition returns `None`.
A tracked definition with no local reader returns an empty list. External
consumers can still observe that value.

Observing a register on a predecessor still gives the value on that
arm after a merge. For example, two full writes of the same word on
different arms give one constant and two definitions at the join.
A repeated arrival from the same writer adds no definition.
See the [branch and loop examples](../../crates/program-analysis/tests/register_snapshots.rs).

Use `entry_constant(&location)` for the independent seed before any
backedge. Use [guarded propagation](guarded.md) for opt-in conditional
register updates and feasible memory addresses.

Use `literal_write(i)` to inspect the destination and value of a direct
load resolved from the declared immutable pool at graph index `i`.
This local fact is available even when the destination was not tracked.

### Finite alternatives

`values_before` and `values_after` return sorted numbers covering the
tracked value at one graph index. A join takes the union. For a modeled
unconditional write, evaluate the profile with each relevant assignment.
Include every integer in a resulting unsigned range, subject to any
proved zero bits. Repeated reads of one location use one assignment.
Distinct locations can lose correlations, including the bytes of a pair.
No branch is pruned. Constants and alternatives use the same visible
and pending states.

A profile can implement `RegisterProfile::result_mask` to guarantee that
all result bits outside a supplied mask are zero. With up to eight
selected bits, consider every submask, including zero. For example,
`x & 0x18` gives only 0, 8, 16 and 24 for an unconstrained input.
ARM, Thumb, PSX, Allegrex, SH-2 and SH-4 use this rule for supported AND
forms. A constant input pair always yields its actual result. Unknown
bits and lost correlations can still admit infeasible combinations.

`MAX_ALTERNATIVES` is 256 both for the distinct numbers at one location
and for the assignments explored by one expression. Exceeding either
limit discards that refinement in full. An unknown input can still yield
a new bounded result through a mask. The separate `verify_value_paths`
domain retains its own rule for unequal joins. See
[checking all memory cases](memory.md#finite-addresses).

### Bits shared by every alternative

Use `analysis.known_bits_before(index, &reg)` or `known_bits_after`
to project the existing finite alternatives. For a complete slice
from another analysis use `KnownBits::from_values`. Empty, unavailable
or over-budget sets supply no bit information. `RegisterValue::known_bits`
returns only the common prefix of an inclusive interval. Interior
values matter. The low bit varies in `0..=2` despite matching endpoints.

On checked paths use `values.known_bits(&reg)`. This retains agreement
before a numeric join loses precision. A definite copy can carry those
bits. A conditional or partial write cannot simply inherit the old
projection. Opaque calls still clear it. [Verified calls](call-regions.md)
can pass preserved registers and exact copies into returned registers.

For inputs 0x30 and 0x31, `bits.masked(0x30)` is `Some(0x30)`, while
`bits.masked(1)` is `None`. A zero mask always returns zero. The query
neither manufactures a full constant nor resolves a control target.

### SuperH

SH-2 and all four SH-4 profiles extend the low byte or word of a known
register with EXTS.B/W or EXTU.B/W. A signed extension requires an exact
source. An unsigned extension can also bound an unknown source. On SH-4
the selected general register bank applies to both operands. SHLL and SHAL
place the former high bit in T. SHLL2, SHLL8 and SHLL16 leave T alone.

Track `Location::SrField(SrField::T)` and the operands to follow the nine
integer CMP forms, immediate and register TST, SETT and CLRT. Use
[`branch_taken(index)`](../../crates/program-analysis/examples/checked_compare_flags.rs)
at a BT, BF, BT/S or BF/S graph node. The decision uses T before any slot.
A missing fact or a non-branch yields `None`. Both graph edges remain.
Inspect the slot's own output for T on departure.

### Allegrex

On Allegrex, track general registers, HI and LO. The zero register stays
zero. Selected word operations include ADDU, SUBU, ADDIU, AND, OR, SLTU,
logical immediates, LUI, shifts and rotations, SEB, SEH and MOVZ with
GPR zero as the test register. EXT zero-extends a field. INS retains the
original destination bits outside the field. Both operations copy the
source for a 32-bit field. Both Allegrex and PSX use the low five bits
for variable word shifts. MULT and MULTU
produce both halves of an exact product. MFHI, MFLO, MTHI and MTLO
transfer each half independently. Loads and unmodeled results such as
division invalidate affected values. On PSX and Allegrex, JAL, JALR to
a writable register, BLTZAL and BGEZAL write PC + 8 before the mandatory
slot. Only control depends on the sign test. Inspect arguments after the slot. The
[tests](../../crates/program-analysis/tests/allegrex.rs) also exercise a
conditional write, the two paths of a likely branch and a call boundary.
A likely link writes the return address on both arms. Only the calling
arm reaches the slot and stops there. The
analysis supplies no memory values, preserved registers or VFPU results.

### MC68000

On MC68000, track the low byte, word or longword of Dn, physical address
registers and individual CCR bits. A7 uses the bank at the instruction.
Unresolved A7 writes invalidate both possible stack pointers. MOVE,
MOVEQ, immediate arithmetic, comparisons and immediate logical shifts
use the operation width for the result and flags. MOVEA.W and MOVEM.W
loads sign-extend into full registers. A MOVEM.W store reads the low
word of each data register. A brief Dn.W index uses only its low word.
See the [width and PC base cases](../../crates/m68000/tests/source_semantics.rs).
Address updates include the two-byte stack step on byte transfers.
`condition_before` queries the incoming flag facts without pruning paths.
At a valid index it returns a Boolean exactly when every assignment of
the missing bits gives that result. Missing bits vary independently.
For example, a known set Z decides both HI and LS even if C differs
between incoming paths. An invalid index returns `None` even for T or F.
The [profile rules](../../crates/program-analysis/src/profiles/m68000.rs) follow
the [Motorola programming manual](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf),
sections 1, 2 and 4. Unsupported results and undeclared loads lose values.

### Z80

On Z80, track individual byte registers, SP and documented flags. Use
`Register16::byte_registers` for BC, DE and HL. Register pairs require
both halves. EX DE,HL, EXX and EX AF,AF′ read the old bytes on both
sides of the exchange. Track the alternate bytes to follow a second swap.
The flags byte and an individual flag cannot both act as
independent sources of truth. A pop or a write to F loses flag constants.
Ordinary propagation follows every structural edge. Use [guarded
propagation](guarded.md) for flag and counter branches. A separate, forward-only
byte-route check can partition declared inputs at known conditions. It
requires an exact flag value for every decision and excludes calls, stack
effects, memory reads, indirect transfers, loops and device behavior.

### V30

`Register8::parent`, `Register8::is_high` and `Register16::byte_registers`
describe the four split registers in [NEC Appendix A.1](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=198).
MOV, XCHG, CBW and CWD can use known byte or word inputs. Track both
halves when separate writes construct a word. For instance, tracking BX
alone loses an intermediate BH when BL is still unknown. Tracking BH,
BL and BX lets a subsequent write to BL complete BX. The same choice
retains a common byte across a join of different words. For
example, after AX = $1234 or $1278, AH = $12 on both paths. Writing
AL = $56 then establishes AX = $1256. An unknown source invalidates
the destination byte and its word. See [register examples](../../crates/program-analysis/tests/v30.rs).

V30 and V30MZ accept complete 16-bit words, ES, DS or SS, and individual
parity, sign, zero, carry or overflow inputs of 0 or 1. CS
comes from placement. The [segment examples](../../crates/program-analysis/tests/v30_memory.rs)
cover LEA offsets, word INC and DEC, immediate word ADD and SUB, segment
moves and the two-byte SP updates of PUSH, PUSHF, POP and POPF. POP into
SP leaves its value unknown. An out-of-range reader value cannot justify
a constant through a narrower view.

### HuC6280

Track the four byte registers and MPR0–7. Selected transfers, immediate
loads, shifts, index changes, stack adjustments and TAM/TMA can supply
constants. T affects which location receives an arithmetic result.
Memory contents and unknown page selections stay unresolved.
See [page operands and image checks](banked-memory.md#huc6280-registers-and-operands).

### W65C816

Seed `Register(Accumulator(Full))` with a 16-bit value to supply the
complete C at entry, including B under M8. Separate A and B seeds
are unsupported. [Whole block moves](repeats.md#whole-instructions-in-a-graph)
require both bytes.

For W65C816 transfers, track the source and destination views. In M8/X16
track both accumulator bytes to follow `LDA #high / XBA / LDA #low / TAX`.
If B is missing, the resulting X is unknown. A known full C supplies A
and B. XBA can also swap a known C when only that view is tracked.
In X16 the low and high views follow a known word. SEP with bit 4 set
clears both high index bytes. With X8 an index transfer to
a wide accumulator zero-extends. Emulation forces the stack high byte to
one on TXS and TCS. These rules apply within a fixed decode profile.

### RP2A03 and W65C816 comparisons

Track the source register and the tested status field, then call
`branch_taken(index)` on the conditional branch. Immediate CMP, CPX and
CPY establish N, Z and C and preserve V. CMP uses the accumulator width,
CPX and CPY the index width. For example, `$00 - $ff` wraps to `$01`
at byte width, so BCC is taken and BMI falls through. A memory operand or
a missing source byte leaves the new N/Z/C unknown. A disagreement on
the tested bit also yields `None`. On W65C816, REP and SEP change just
the selected status bits within the fixed profile.
See the [comparison checks](../../verification/compare-flags.md).

### RP2A03

On RP2A03, select A, X, Y, S and individual status fields. Immediate loads,
transfers, index increments and decrements, stack deltas and explicit flag
assignments can establish constants. S wraps in eight bits. A pull can
therefore establish S even when the pulled value is unknown. Memory contents,
unofficial opcode results and cartridge bank selection remain unknown.

### SM83

On SM83, track the physical high and low bytes returned by
`Register16::byte_registers`, or SP itself. `pair_before` requires both bytes
to be known. An unknown byte, a conflicting definition at a join or a
missing input loses the pair. `memory_accesses(i)` refines the existing
byte accesses from the values immediately before graph instruction `i`.
HL post-increment and post-decrement use the old pair. High-page C
needs only C. Stack and unresolved operands remain symbolic and every
access retains its original kind and occurrence. Selected bit, shift
and rotate operations fold known bytes using the
[RGBDS rules](https://rgbds.gbdev.io/docs/gbz80.7). Through-carry rotates
also require the incoming carry to be tracked and known.
`AssembledProgram::instruction_label` checks
a label against instruction starts, including programs with embedded data.
A consumer must bind the bank, mapping and restart handlers separately.

### ARM and Thumb

On ARM and Thumb, track physical registers selected by the analysis point. R0–R7
are available even with an unknown mode. Unresolved bank selectors and
the program counter are excluded. ARM946E-S extensions retain their own
access and flow facts. Both cores fold shared ARMv4T forms, including
unconditional scalar and multiple-transfer base updates. ARM946E-S also
tracks the updated base of LDRD and STRD. The loaded pair remains unknown.
Thumb AND can bound a register with a known mask. ARM-state MOV, ADD,
SUB, AND and ORR accept rotated immediates and registers
with LSL, LSR, ASR or ROR. Register counts on both ARM and Thumb use
the low byte only. A count of zero keeps the input. Immediate right
shifts encoded with zero select LSR/ASR by 32 or RRX. RRX and unknown
counts lose the value. Conditional writes retain the previous definitions
and lose the constant. An exchange address retains bit zero. A consumer
following it must check the required destination state and address.

For ARM MUL and MLA, track both factors and any addend. For UMLAL and
SMLAL, track both halves of the old accumulator too. UMULL and SMULL
only need the factors. The high and low destinations both use the
pre-instruction inputs, even when an operand aliases a destination.
Thumb MULS reads the old destination and a distinct low register.
Use [guarded propagation](guarded.md#arm-and-thumb-conditions) to follow
conditional writes, flags and subsequent branch outcomes.

Equal register values can coexist with different status writes. For example,
MOV and MOVS can produce the same word in R4. Inspect the instruction's
flag accesses when flags matter. MSR to the CPSR control field keeps ARM state on every defined path.
User mode ignores a control write. An unconditional privileged immediate
can select a known new mode. The register form leaves the next mode
unresolved in privileged code, even when a preceding instruction supplies
a constant. Subsequent banked writes then have multiple possible destinations.
[ARM tests](../../crates/program-analysis/tests/arm.rs) cover both boundaries.

### Entry values and immutable words

`RegisterAnalysis::analyze_with_inputs_and_literals` checks entry values and
immutable image words in one analysis. Only the entry bindings seed registers.
Recognized loads can then supply values from the image.
`RegisterAnalysis::analyze_with_literals` accepts an additional list of
aligned, immutable four-byte words in image order. It checks the full
inventory for encodability, address wrap and code/pool collisions, and
rejects repeated words. ARM and Thumb literal LDR use the profile's
resolved memory reference for an unconditional word load. For ARM-state
LDR the profile reads the aligned little-endian word and rotates it right
by `8 * (effective_address & 3)` on normal completion. The pool declaration
itself must still be aligned. No rotation applies to a halfword. SH-2 reads
big-endian MOV.L. SH-4 reads little-endian MOV.L and sign-extends either
MOV.W half. A missing word or an unsupported load supplies no constant.
The caller establishes mapping, immutability and non-aliasing, including
through external effects.

### Folding and delayed loads

The [profile rules](../../crates/program-analysis/src/profiles.rs) fold selected
immediates, copies, arithmetic, address construction and link values.
They assume normally completing instructions. They infer no undeclared
memory contents, callee effects, ABI promises or timing. On PSX, an integer load
or supported coprocessor read into a nonzero GPR leaves the old value
visible for the next instruction. This includes a load in a slot followed
by a read at the branch destination. `pending` identifies the incoming
edges with that hazard. Carry `delayed_write` into any external continuation.
The [IDT R30xx manual, § load delay](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=113)
allows a consecutive LWL and LWR in either order targeting the same GPR.
Forward the pending result to the merge input only. Reject this exception
when the second instruction also needs that GPR as its address base.
Check execution edges, including edges out of a slot. Inventory order
does not imply adjacency. The second load starts a new delay. An ordinary read in
that delay has no guaranteed merged value. Retain the earlier possible
origins conservatively. Other collisions, including write cancellation,
are outside this policy. Forwarding alone proves no relationship between
the addresses of the two loads.
[PSX COP0 selectors 16–31](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#cop0r16-r31-na)
leave the destination unchanged and introduce no delay. See
[MIPS guards](mips-guards.md) for conditional consumers of an old value.
The ordinary `live_in` query still requires immediately visible writes.

For routines that must never consume an earlier value during a load delay,
`program_analysis::verify_ready_paths` adds a stricter policy to
[`verify_paths`](paths.md#checking-every-path-through-a-routine). It selects the
profile's slot rules and carries the pending location alongside the caller's
proof state. It assumes no pending input at entry or after a summarized call.
Except for this forwarded merge input, an immediate read or write of
overlapping storage fails, as does a pending
result at a call or exit boundary after its slot. A load in an internal
branch slot reaches each successor. A join with different pending locations,
including an arrival without a pending result, fails conservatively.
This uses the same register delay rules as `RegisterAnalysis`. It adds no
timing model or hardware interlocks.

## Values and byte ranges on checked paths

`program_analysis::verify_value_paths` combines the readiness check with
derived register values. The caller's proof state and pending register
still have to agree exactly. Each tracked value survives a join only if
all arrivals agree. A disagreement loses that value and propagates the
loss through subsequent instructions, even around loops. No value can
remove a control edge. A policy requiring a known value must reject an
unknown result.

The policy sees values before the instruction for address operands and
after the instruction for results. At a delayed call, check arguments
after the slot. On return only fixed architectural constants remain.
Delayed, conditional, unresolved and unsupported writes lose their values.
A known overlap can supply a constant only if the profile accounts for
every bit in the requested view. MC68000 data registers, V30 byte and
word registers and W65C816 accumulator and index views use this rule.
`RegisterProfile::combined_constant` is reserved for multiple unconditional
overlapping writes such as XCHG AL,AH or XBA. It reads the original input
for both halves. Possible earlier definitions are retained. Conditional
writes, unresolved aliases and unknown register banks cannot use this rule.
Memory contents, physical aliases and callee behavior remain outside
this analysis.

`verify_value_paths_with_policy` also takes the explicit call and edge
[policy for checked paths](paths.md#additional-routine-policies). An edge transfer can update only the caller's
state. For example, a zero test on an external result can put distinct
obligations on the two successors after its slot. The transfer cannot
rewrite a register fact, mask a pending load or discard a successor.
The caller must still justify any proposed indirect interface or address
before the slot and all assumed effects at the call boundary.

All register profiles can fold constants. For PSX, Allegrex, SH-2, SH-4, ARM and Thumb
integer registers, selected copies and additions can also preserve a signed byte
offset from a named entry register, modulo 32 bits. Selected masks, shifts
and zero extensions can bound an unsigned index. A bound that could wrap
is discarded. V30 subregisters and fixed-width W65C816 profiles retain
their own constant and overlap rules without assuming flat word addresses.

`RegisterAnalysis::analyze_with_inputs` and `verify_value_paths_with_inputs`
can bind distinct tracked 32-bit entry bases to caller-supplied constants.
They also admit the [narrow inputs](../../guides/memory.md#check-memory-permissions)
declared by `RegisterProfile::accepts_input` at that point. These inputs
have exact values in their own width and cannot act as symbolic word bases.
The former keeps the [entry origin](../../crates/program-analysis/tests/entry_values.rs)
in the reaching definitions until a write supersedes it. Such a proof
applies only to the specified inputs. An input cannot override an architectural constant,
constrain an undeclared register view or supply a callee result. Each re-entry
merges with the original assumptions. A consumer checking a finite input
domain must establish that domain independently and check each member.
Selected PSX integer comparisons, subtractions and both words of MULT,
MULTU, DIV and DIVU can be folded for exact operands. MFHI and MFLO read
the corresponding result. MTHI and MTLO set one word and invalidate
the other even when it might already be settled. See the [PSX rules](../profiles/mips.md#playstation-r3000a)
and [divide edge cases](../../crates/program-analysis/tests/psx_products.rs).
This supplies no timing or interrupt restart guarantee.

`RegisterValue::access_span` applies a signed displacement and a byte
width to a known numeric base or a bounded interval of bases.
`ByteSpan` checks the first and last byte of nonempty transfers and
strided accesses with unsigned, nonwrapping arithmetic. A strided span
includes gaps. The caller establishes the allocation, alignment and valid
entry bases, identifies the instruction's access width and checks order
and multiplicity in its path state. A relative offset alone says nothing
about a physical address or the size of its allocation. These are consumer
proofs over existing location accesses. They introduce no new ISA facts,
encoding forms, semantic coverage obligations or execution observations.

The [value closure test](../../crates/program-analysis/tests/value_closure.rs)
compares two return-value claims against all reachable block and bit
pairs in 1,728 small routines. It includes late arrivals, loops and
overwrites in branch slots. Its guarantee is limited to this finite model.
