# Guarded register and address propagation

[Profile coverage and open cases](guarded-coverage.md) · [ARM products and Thumb branches](arm-results.md)

Start with concrete paths. A permitted access must cover the operand on
every arrival where the instruction executes, including a later trip
through the same point. Independently test both the set of addresses and
the permissions. A policy allowing both possible addresses could hide a
missing path.

## Source rules

* [ARM DDI 0084D §4.2](https://iitd-plos.github.io/col718/ref/arm-instructionset.pdf#page=5)
  tests the incoming flags. A failed instruction leaves its base unchanged.
  [Post-indexed STR](https://iitd-plos.github.io/col718/ref/arm-instructionset.pdf#page=27)
  stores at the old base and updates the register for the next instruction.
  [RRX](https://iitd-plos.github.io/col718/ref/arm-instructionset.pdf#page=14)
  and ADC both consume the same incoming carry. See [ARM conditions](arm-guard.md)
  and [carry and shifts](arm-carry.md).
* [SH-2 §6](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=167)
  and [SH-4 §9](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=250)
  select the destination of BT/S or BF/S from the incoming T. Both
  outcomes execute the next instruction and carry its effects forward.
  [SHLL](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=399)
  copies the old bit 31 into T and replaces the operand with the shifted word.
* On [MOS and WDC comparisons](compare-flags.md), BCC observes a borrow
  and BCS observes no borrow. LDX preserves C. Check the resulting index
  in both the 16-bit absolute and
  [24-bit long indexed](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=18)
  address spaces.

## What the proof establishes

[GuardedPaths](lean/Proofs/GuardedPaths.lean) defines a finite execution
prefix by its arrivals. A guard can preserve the whole incoming state or
apply an update. The model tracks one physical value and one whole flag
assignment. An update can assign, transform or forget the value. Its
possible result flags may depend on the old value. The delayed case
combines the decision and the slot in a single direct step.

The abstract graph gives slots their own vertices. `covers` and
`mandatory` establish inclusion of each concrete arrival and required
slot, including backedges and coincident branch destinations.

* For one constant per assignment, [Worklist](lean/Proofs/Worklist.lean)
  gives termination on finite graphs. A completed run is closed and is
  below every closed table containing the entry. Conflicting values
  under one assignment must become unknown.
* For bounded alternatives, `Alternatives.stable` takes a table where
  every further [bounded union](lean/Proofs/Choices.lean) leaves the
  result unchanged. A finite result for a transform contains precisely
  the values with a common witness for the new status and value before
  the join. An over-budget union admits every value. `all_addresses` and
  `slot_addresses` require permission for every represented active base.
  An unknown active base cannot pass this check.

The [bounded-union queue](lean/Proofs/GuardedBudget.lean) has a separate
termination argument. Flatten a finite set of vertices and statuses into
one cell per tracked value plus a presence cell for first discovery.
A strict union grows the sorted set or loses it to unknown. A cell with
`n` known values can change at most `limit + 1 - n` more times. Unknown
has no further changes. Charge at most one new queue entry per change.
Every finite prefix of pops and changes has length bounded by the initial
queue length plus twice the sum of all remaining changes. This assumes
finite processing per pop and excludes unscheduled insertions.

These theorems assume accurate instruction effects, entry values and
control destinations. Termination of the constant model does not establish
termination of a program or verify the Rust work queue. The bounded model
checks closure, with no claim of minimum size. Profile transfers, aliases,
multiple-register expressions and their budgets require separate checks.

## Public comparisons and controls

Run `verification/check.sh analysis` for the
[Lean cases](lean/AnalysisInputs/GuardedPaths.lean) and
[Rust receiver](compare/analysis/guarded_paths.rs). Each profile decodes
literal instructions. The two executable projections have separate
exactness theorems against concrete witnesses.

| Tag | Rows | Observations |
| --- | ---: | --- |
| `guardedBase` | 48 | ARM7TDMI and ARM946E-S. Compare an unknown word or 0, 1, or the maximum word against 0 and 1. ADDNE or post-indexed STRNE advances a base at 0, 0x02000000 or 0xfffffff8. Check the possible write, the subsequent LDR addresses and two one-word read policies. |
| `guardedSlot` | 12 | SH-2 and SH-4 PR0/SZ0. Cross clear, set and unknown T with BT/S and BF/S and both replacement bits. Observe both destination masks and the next branch. The unselected arm has an empty mask. |

For a focused check run `cargo test --locked -p program-analysis --test guard_oracle`.
The [literal tests](../crates/program-analysis/tests/guard_oracle.rs)
include ARM branch-specific stores, a two-address backedge, ADCS with RRX,
banked SH-4 PR1/SZ1 stores and indexed RP2A03 and W65C816 writes.
The [SH and MOS](../crates/program-analysis/src/guarded/proofs.rs) and
[ARM](../crates/program-analysis/src/guarded/arm/proofs.rs) Kani harnesses
check selected production transfers on symbolic inputs.

To challenge the model, change only the named rule, leaving the direct
path definition and expected result fixed.

| Change | Independent witness | Obligation |
| --- | --- | --- |
| Apply a failed update | ADDNE with Z set must preserve the base | `covers` |
| Exchange the two delayed destinations | BT/S at 2 with T set and displacement 2 selects 10 | `covers` |
| Bypass a slot on fallthrough | BT/S with T clear must visit the word at 4 | `mandatory` |
| Compute T from the modified register | SHLL on 0x80000001 and 0x40000002 delivers 2 with T set and 0x80000004 with T clear | `outgoing_bit` |
| Advance by eight | At base zero and unknown input the two loads start at 0 and 4 | `bases_exact` |
| Store at the advanced base | An executing post-indexed store from zero writes at zero | `stores_exact` |
| Sample T after the slot | BF/S with clear T and SETT reaches the target with T set | `delivered_exact` |
| Enqueue twice on one change | At limit 1 a singleton becoming unknown after one pop would permit two more pops, giving four events under a bound of three | `GuardedBudget.bounded` |
