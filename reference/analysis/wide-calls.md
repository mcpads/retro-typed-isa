# VR4300 and R5900 function contracts

[Call guide](../../guides/calls.md#vr4300-and-r5900) · [MIPS profiles](../profiles/mips.md) · [Verification](../../verification/wide-calls.md)

Use [`program_analysis::calls::wide`](../../crates/program-analysis/src/calls/wide.rs)
for complete integer functions. A successful check establishes each declared
interface on the covered normal returns, conditional on the entry facts,
external interfaces and stack placement below. The caller selects the
convention. The CPU profiles supply encoding, storage effects and control flow.

| Interface | Entry and edge addresses | Scalar contract | Additional preservation |
| --- | --- | --- | --- |
| `verify_vr4300(functions, alignment, fr)` | Full `u64` | All 64 GPR bits | Choose `StatusFr::Zero` or `One` for the set |
| `verify_r5900(functions, alignment)` | Virtual `u32` | GPR bits 63..0 | `preserves_upper` covers bits 127..64 independently |

## Entry and return

Supply a single entry and the entire placed instruction inventory per
`Function::new`. A `Function::external` states a trusted returning interface.
The checker rejects duplicate or overlapping owners, unreachable instructions,
missing call targets and recursive dependencies. The [path policy](paths.md)
owns local branches, mandatory and taken-only slots and structural exits.
No value assumption removes an edge. Loops require a path to an exit.
Termination is outside this check.

1. A JAL or JALR writes the address after its slot to r31. For JALR, give
   each owner and its target to `with_indirect_calls`. The pre-slot register
   must establish the declared target. VR4300 uses all 64 bits. R5900 uses
   the low 32 bits and writes a zero-extended link to bits 63..0.
2. The call slot sees the link and may reuse the sampled source register.
   It must leave the scalar link intact. Check the child's entry requirements,
   stack alignment and writable byte count at the end of that slot.
3. On return to the caller, keep SP, architectural zero and declared facts.
   Apply all results simultaneously to the post-slot arguments. Other
   registers, including r31, can change.
4. JR r31 must sample the original return address **before** its slot.
   Check SP balance, preserves and returns **after** the slot. If r31 must
   itself survive, list it in `preserves`.

See [NEC VR43xx pp. 436–438](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=436)
and [EE Core v6.0 pp. 66–68](https://docs.alexrp.com/mips/ee_insns.pdf#page=66).

## Register facts

`requires` takes unsigned inclusive `u64` ranges. A singleton fixes all
64 scalar bits. `word_inputs` requires bits 63..31 to agree. It may
include r31. Every call to that function must prove the requirement,
including calls with a link above 2³¹. Entry bindings to zero or SP, two
requirements on the same register and empty ranges are invalid.

`preserves` promises exact scalar identity. On R5900, list a register in
both preservation lists to require a 128-bit identity. SP balance covers
its scalar part. `returns` can specify an `Output::Range` or an
`Output::Entry` of an ordinary entry GPR. Exclude zero, SP and r31 from
range inputs, result destinations and result sources. Each scalar output
has one guarantee. A shared numeric range alone cannot establish identity.

At a join require compatible frame depths and pending transfers. Retain
common identities, the enclosing interval of two bounded values, or a
shared low word when the high bits differ. Arithmetic on exact operands
can use the profile's constant rules. An unproved or partial register
write loses the affected facts. ADDU or ADDIU by zero needs a WordValue
to justify a copy. SLL by zero establishes sign extension itself.
See [VR4300 pp. 373–374](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=373)
and [503](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=503),
[EE pp. 26–27](https://docs.alexrp.com/mips/ee_insns.pdf#page=26)
and [104](https://docs.alexrp.com/mips/ee_insns.pdf#page=104).

## Stack and assumptions

Entry SP has the supplied power-of-two alignment of at least four bytes.
The caller provides a stable, nonwrapping stack within one sign-extended
32-bit address interval, disjoint from code and free of aliases or
interference. All SP positions and accesses must fit this placement.
Supply a valid incoming return address, the chosen profile context and
normally completing execution. External implementations must observe the
same convention, restrict their stack writes accordingly and restore SP.

Use ADDIU or DADDIU on SP to adjust depth. Ordinary SP-relative loads
and stores require provable natural alignment. Each access must lie
between current SP and the end of the incoming `stack_arguments` area.
Released bytes and all bytes lent to a child lose their saved values.
Even a one-byte overlap matters. A narrower load may recover low bits
that still have a common origin.

| Spill and reload | Proof available |
| --- | --- |
| SD and LD | The scalar identity if all eight bytes survive |
| SW and LW | Low 32 bits followed by sign extension. Enough for EE JR. A VR return or full preservation needs proof of the original sign extension |
| SD followed by LW of the low word | Offset +4 on big-endian VR4300, +0 on little-endian R5900 |
| R5900 SQ and LQ | Each half tracked separately. The effective address selects its containing 16-byte block after addition. Require at least 16-byte entry alignment |

See [EE LQ](https://docs.alexrp.com/mips/ee_insns.pdf#page=141)
and [SQ](https://docs.alexrp.com/mips/ee_insns.pdf#page=287).
The [instruction adapters](../../crates/program-analysis/src/calls/wide/architecture)
exclude non-SP memory, unaligned merge forms, atomics, cache and coprocessor
instructions, conditional links, tail calls and arbitrary indirect jumps.
The check covers GPR obligations. It does not establish physical placement,
device effects, trap freedom, HI/LO or FPU preservation.

`Proof::calls` gives ordered edges and post-slot depths. `reachable`
includes the root and concrete dependencies. `assumptions` includes unused
external entries. `stack` gives the local peak and the maximum checked
chain, excluding the incoming argument area. `bound()` is absent whenever
a reachable callee is external. The separate [word-call checks](call-obligations.md)
for placement, aliases, budgets and write certificates operate on `calls::Proof`.
