# Object fields and SuperH checks

[Static semantics](../../SEMANTICS.md) · [Field guide](../../guides/fields.md#object-fields-and-superh-routes) · [Function contracts](calls.md#function-contracts-across-calls)

## Object field reads

`Function::with_field_reads` binds a word load to a register at function
entry plus a signed byte offset and names the destination and its consuming
instructions. The address must resolve exactly before the load. Every path
reaching each named use must carry that definition in the same register.
A use must read the register unconditionally. A read followed by a write
in one instruction consumes the old value. Replacing the register or
returning from a call ends this evidence. A join retains only definitions
that agree on all incoming paths. Mandatory slot and load delay rules still
apply.

The supported loads are PSX LW and SuperH MOV.L with a register, a
displacement or an R0 index. The declared base and destination must be
general registers other than SP, the link and architectural constants.
The displacement is a multiple of four. Load sites are unique within
a body, with a nonempty list of distinct uses in that same body.

The caller supplies a valid aligned object and the intended field layout.
Reading a particular address proves neither its contents nor the identity
of the last writer. A site requirement does not prove that the site runs
on every invocation or what a later computation does with the value.

## Object field updates

Field reads are available in each word-call profile. Updates and the
SuperH routes below use the shared [`field-routines` feature](policies.md#choosing-features).

`Function::with_field_updates` links a declared field read to a particular
store. Between the two, the loaded register may undergo explicit constant
additions. A SuperH test may read this register and other general registers
and write only T. Its result is outside the update contract. The verifier
adds the deltas modulo 2 to the power of 32 and
requires the resulting register to supply one full word to the original
entry-relative address. The interval is straight-line and excludes branch
slots, side entries, intervening memory accesses and calls. Unresolved
addresses and unsupported operations fail. The existing store policy still
has to authorize the destination and account for other aliases.

This is a local read, compute and store relation. It does not promise
atomicity, an initial value, persistence after the store, or visibility
to other code.

## SuperH field routes

`Function::with_field_routes` checks the first declared destination
reached from a particular field load, conditional on reaching that load.
Each query specifies either the loaded word or the result of a declared
update of that word. In the latter case the comparison must see the same
value as the store, even if the store intervenes between test and branch.
Adding a fixed word modulo 2 to the power of 32 is a bijection, so the
updated value also ranges over all words. The caller supplies disjoint
inclusive ranges of raw 32-bit values and a destination for the remainder.

Use the checked body's edges. Interior edges must go forward, with no
side entry. Stops may be earlier in the body but never in a delay slot.
Allow BT and BF using one reaching T definition, BRA with a NOP slot,
and straight-line work preserving the tested register and T. Exclude
calls, other stores and transfers. Compare against a sign-extended EQ
immediate, zero (PL or PZ) or a proved register constant (EQ, GE, GT,
HS or HI). Split the domain at the sign bit, at each comparison constant
and its successor, and at every requested range boundary. All comparisons
and the expected destination are constant on each resulting interval.
Check one representative of every interval, retaining both edges in the
ordinary call verification. No reachable state set, eventual execution,
or effect after the first destination follows from this check.

## SuperH comparisons between loads

`Function::with_comparison_routes` applies the same first-destination
rules to two independently varying loads on SH-2 and SH-4. Name each
load by its PC and result width (sign-extended MOV.W or full MOV.L).
The earlier load starts the decision. Require straight-line control
through the later load, two distinct destination registers and a live
definition for each operand. The caller proves the addresses, alignment
and table layout separately. These checks do not assume a memory value.

Compare the two loaded words in either operand order with EQ, GE, GT,
HS or HI. Each branch must receive T from a unique such comparison.
The claim supplies a signed or unsigned ordering and a first destination
for less, equal and greater. For equal sign bits the two orderings agree.
For differing sign bits the orderings are opposite and determined by
which operand has the sign bit. These five cases exhaust every joint
outcome of the supported predicates. Zero, one and minus one suffice
to witness them even for sign-extended halfwords. A counterexample
identifies both loads, both words and both destinations. This does not
establish that a particular pair occurs during execution.

## SH-4 call arguments and converted fields

`verify_sh4_call_setups` adds obligations to the SH-4 call proof in
primary-bank single precision and single transfer mode. A setup is a
straight-line interval through a call and its delay slot. Control may
enter only at the first instruction. The target is sampled at the call,
the argument registers after the slot. The check uses the final incoming
register facts at each instruction and never refines the call graph.

Name integer inputs by entry register or by load PC and width. Byte
and halfword loads sign-extend. Full words keep their bits. Copies
preserve origin, and additions of proved constants accumulate modulo
2^32. For a converted field, prove that this integer reached FPUL, that
FLOAT produced the stored single lane and that a four-byte FMOV wrote
the declared entry-relative offset exactly once. All stores in the
interval must be accounted for. Other writes discard affected facts,
including aliases. A match establishes the conversion and its source,
without predicting a floating-point result or exception behavior.

The caller proves the load addresses, alignment, mapping, valid objects,
physical disjointness and ordinary completion. The pointed-to data and
the callee's behavior after entry are separate obligations.

## SH-4 constant field initialization

`verify_sh4_initialized_calls` extends the same interval through the call
slot with required 32-bit field values. Each store must satisfy exactly
one declaration, either a constant bit pattern or a conversion from a
named integer. Keys are disjoint across both sets. A constant store
requires an unconditional MOV.L or single-lane FMOV, a proved address
relative to an entry register and a known source at the store PC.
The ordinary caller-supplied store policy still applies.

The constants come from incoming register facts after joins and call
effects. A value set before an earlier call needs a preservation guarantee
or another proof of its value on return. FLDI0 and FLDI1 supply exact
single-lane bits. No floating-point arithmetic or equivalence between
different bit patterns is inferred. Proving an interval after a call
requires the caller to anchor its start to the return site and account
for writes outside the interval.

## SH-2 longword selection and word stores

Two local checks consume placed SH-2 instructions. Each starts at a
declared independent entry outside a delay slot, assumes normal completion
and uses immutable, big-endian literals supplied separately from text.
The caller establishes the mapping including aliases, checks incoming
edges and is responsible for live registers and the destination code.

* A selector reads one aligned longword through a known address. PC-relative
  loads supply constants. CMP/EQ feeds an adjacent BT or BF that skips one
  replacement of the jump register. Check its value on each edge before
  the join, then the common JMP and NOP slot. Equality with one exact key
  and its complement partition all 32-bit inputs. A matching word says
  nothing about the rest of the object or which destination is available.
* A single MOV.W load starts a chain of operations on the low 16 bits.
  Track copies, unsigned multiplication through MACL, addition and masks
  from exact PC-relative word literals. Each operand comes from the required
  step or the named entry register. The final MOV.W must store the last
  result at the declared register or sum of registers, optionally in the
  slot of a BRA to a declared exit. Word sign extension and overflow above
  bit 15 cannot affect the low bits for these operations. No other write
  to memory is allowed. The caller checks the data addresses, alignment,
  disjointness and the origin of the entry values.

These checks reject unsupported fragments. They add no dynamic targets
to the ordinary graph and make no claim about invocation or coverage.
