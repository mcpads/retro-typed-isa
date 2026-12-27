# Checking instruction conditions

Run `verification/check.sh conditions` from the repository root. The
[Lean generator](lean/ConditionCases.lean) describes the admitted operands
or flag truth tables. The [Rust comparison](compare/conditions/main.rs)
enumerates inputs separately and starts with instruction bits. It checks
the meaning of named operands before accepting a byte round trip.
[Address cases](addresses.md) check targets and slot placement separately.

## What a condition check establishes

- [Profile cases and sources](condition-profiles.md) list the instruction
  forms and modes covered in all 20 CPU crates. The 5,273 input rows
  are shared across profiles, placements and operand combinations.
- [Kani domains](condition-kani.md) cover selected Rust paths with
  symbolic operands. Run each group with `verification/check.sh kani`
  followed by the group name.

[FlagTests](lean/Proofs/FlagTests.lean) maps raw fields to Boolean
functions. For up to five input bits, [Predicate](lean/Proofs/Predicate.lean)
proves that each bit in the packed table gives the predicate at that
input. A flag is required exactly when some pair of inputs differing
only at that flag changes the decision. Agreement on all required bits
is sufficient for the same decision. A constant predicate needs none.

[Comparison](lean/Proofs/Comparison.lean) checks 58 selectors against
integer order. For words in `[0, 2h)`, subtract the unsigned operands,
wrap once on borrow, and interpret the result in `[-h, h)`. Compute
overflow separately from the exact signed difference. The proof
relates the resulting flags to equality and unsigned order, plus
signed order for ARM, Jcc, MC68000, V810 and TLCS-900/H. The Zilog
and 6502 families contribute equality and unsigned carry tests.
This states what the conditions mean given those flags. It makes
no claim about which earlier instructions set them. See the separate
[producer checks](analysis.md#conditions-after-comparison) for MC68000
CMPI and Z80 CP.

The [Rust receiver](compare/conditions/flags.rs) gives each decoded
name a meaning, checks the polarity against the table and compares
the set of unconditional reads to the required bits. Opposite predicates
can read exactly the same flags. Each [Kani mask](predicates/inputs.rs)
must also agree with the Lean result. Extra storage, writes in place
of reads and conditional flag reads fail. Reordering or repeating the
same fact within a set is immaterial.

The truth tables describe the instruction. A static profile need only
report the facts in its contract. These checks do not execute branches,
derive inputs from prior instructions or establish the state of a device.

## PS1 dispatch

[IDT SLTIU](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=274)
compares the unsigned selector with the sign-extended immediate.
[BEQ](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=225) samples
both registers before the slot. The [dispatch contract](../reference/analysis/dispatch.md)
requires distinct nonzero selector and result registers and a positive
signed 16-bit count.

[Guard](lean/Proofs/Guard.lean) proves that BEQ takes the default exactly
on out-of-range inputs iff its operands are the result and zero, in either
order. Two observations suffice. At selector zero with all other inputs
zero, exactly one operand must be the result. At selector equal to the
count with other inputs set to one, the other operand must be zero.
[Kani](../crates/program-analysis/src/dispatch/proofs.rs) checks this
criterion on the guard used by `verify_psx`, varying all four register
numbers and the entire signed immediate, including rejected cases.

The [public API comparison](compare/conditions/psx.rs) tries all 32⁴
register tuples for one seven-instruction body with a two-entry table.
Each of the 1,024 rows identifies a selector and a result register and
lists every admitted ordered BEQ pair. Check the decoded instructions,
slot that scales the selector, separate load delay, jump and destinations.
Other bodies, entry state and table immutability remain caller obligations.

## ARM7TDMI

[ARM7TDMI Table 4-2](https://www.ele.uva.es/~lmarques/Docencia/Sebmp/ARM-InstructionSet.pdf#page=5)
defines the condition field. [ArmCondition](lean/Proofs/ArmCondition.lean)
proves the packed tables against Boolean expressions and proves that
every pair of distinct fields can change the outcome of a conditional
assignment with different old and new values. Bit `i` represents NZCV = `i`.

Check ARM-state `MOV r2,#imm` without a flag update for all 15 defined
conditions, 4,096 rotated operands and 16 flag combinations. The
[named condition](predicates/arm.rs) determines a predicate independently
of its enum ordinal. The comparison checks the tables used by
[Kani](kani/branch/arm.rs) against the Lean stream. The two checks
cover the same word domain. Code 15 is outside it. Evaluating this
predicate tests the meaning of the decoded instruction. The
[register analysis](../reference/analysis/registers.md) itself may have
unknown flags and retain multiple reaching definitions.
