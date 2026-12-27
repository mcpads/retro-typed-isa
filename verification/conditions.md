# Checking instruction conditions

Run `verification/check.sh conditions` from the repository root. The
[Lean generator](lean/ConditionCases.lean) describes the admitted operands
or flag truth tables. The [Rust comparison](compare/conditions/main.rs)
enumerates inputs separately and starts with instruction bits. It checks
the meaning of named operands before accepting a byte round trip.
[Address cases](addresses.md) check targets and slot placement separately.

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
