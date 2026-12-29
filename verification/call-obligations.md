# Checking stack and write obligations

[Public contracts](../reference/analysis/call-obligations.md) · [Checks](contracts.md) · [Kani](contracts-kani.md)

Run `verification/check.sh contracts` and `verification/check.sh kani contracts`.
These models take an acyclic collection of definitions with local facts.
The [PSX comparisons](compare/contracts/main.rs) build actual instruction
inventories, including the link and delay slot. Expected chains and
stores come from independently specified listings.

## Costs and proposed peaks

[CallLimits](lean/Proofs/CallLimits.lean) defines legal paths inductively.
A path stops at a local peak, an external target or a guarded callback.
The bill adds the suspended depths to the terminal cost using natural
numbers. A ranking gives finite path enumeration. The model checks exact
budget keys, overflow and the limit in that order. The Rust producer uses
an iterative graph traversal.

[CallPeak](lean/Proofs/CallPeak.lean) relates the local certificate rule to
the maximum of all legal paths. With exact budget coverage and decreasing
rank, each local row must dominate every outgoing alternative and be
attained. Two sites at depths 8 and 4 with a 24-byte child illustrate
both directions. A claim of 36 dominates but is unattained. A claim of
28 is attained but misses the deeper site. A claim of 32 passes. A
correct maximum alone cannot compensate for an omitted budget.

The [704 cases](lean/ContractInputs/CallLimits.lean) include two calls
to one function, two JALR sites using one callback word, different
depths after slots, an unrelated root and open or closed dependencies.
The [receiver](compare/contracts/call_limits.rs) checks sites before
comparing costs. There are 528 malformed budget inventories, 20 overflows,
33 exceeded limits and 123 accepted results. A valid row also exercises
altered certificates. See the [stack limit tests](../crates/program-analysis/tests/call_limits.rs).

## Storage

[CallStorage](lean/Proofs/CallStorage.lean) connects the private reservation
to the union of bytes used by the legal chain bills. It specifies separate
incoming arguments and save bytes, even when an output is far above the
arguments. Membership and separation use individual storage identities.
The Rust implementation projects disjoint intervals through windows and
checks sorted neighboring pieces, then looks up protected spans.

The [128 cases](lean/ContractInputs/CallStorage.lean) cover 23 layouts and
105 map changes. A definition at `0x1000` suspends eight bytes, calls a
routine with a 16-byte allowance and saves S1 at SP+16. Its argument area
has eight bytes. A detached routine at `0x3000` has no stack demand.
Both require the whole fixed inventory. The [Rust receiver](compare/contracts/call_storage.rs)
checks the producer and independently proposed peaks. Both approve 77
and decline 51. The receiver rejects 145 incorrect peaks on the successful
layouts. [Additional tests](../crates/program-analysis/tests/call_storage.rs)
use two sparse outputs, the top byte of the address space and a single
overlap at the end of each type of object.

## Stores versus final values

[WordWrites](lean/Proofs/WordWrites.lean) defines occurrence using a legal
path ending in a concrete definition and an entry-local store. An exact
proposal needs both inclusions and no duplicates. A no-write request
requires a closed scope and the absence of an occurrence for every
distinct named word. An external or guarded dependency supplies an open
path witness even when its return guarantee preserves every word.

The [112 cases](lean/ContractInputs/WordWrites.lean) cover 60 closed scopes,
32 unknown roots, 12 external paths and eight callback paths. The
[Rust receiver](compare/contracts/word_writes.rs) includes a grandchild,
a detached store, repeated calls, call slots and return slots. A leaf
loads the original value, stores zero and restores the value on return.
Both store sites remain required. An overinclusive proposal can also fail
by naming a real site from the wrong root.

## Symbolic Rust checks

| Harness | Claim |
| --- | --- |
| [repeated_target_costs](../crates/program-analysis/src/calls/limits/solve.rs) | Two sites with arbitrary suspended depths within the local peak and one arbitrary child cost. Compare overflow, maximum and tie selection with widened arithmetic. |
| [placed_bytes](../crates/program-analysis/src/calls/storage.rs) | Membership of an arbitrary byte in private, argument and save spans, including domain overflow. Uses the entire address domain as the allocation. |
| [grant_against_four_bytes](../crates/program-analysis/src/calls/memory.rs) | One writable and one distinct literal word. Compare the range rule with all four individual bytes. An unknown pointer still needs the caller's disjointness assertion. |
| [callback_zero_test](../crates/program-analysis/src/calls/superh4.rs) | Typed SH-4 TST and BT, BT/S, BF or BF/S selectors with arbitrary registers, register contents and displacement in PR=0, SZ=0. An admitted condition agrees with a zero pointer. Rejected combinations have counterexamples. |

[SH-4 tests](../crates/program-analysis/tests/sh4_words.rs) specify MOV.L,
TST and branch fields from the [Renesas software manual](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=353),
pp. 331–334 and 342–343 and §§9.5–6, 9.9, 9.11–12, 9.49 and 9.101.
Raw instruction words and all four PR/SZ settings are tested separately
from the typed predicate proof.

## Independence and limits

The models depend on complete local event inventories, valid calling
conventions, accurate external budgets and storage identities. Their
theorems do not prove Rust control-flow extraction, external bodies or
the machine code of a consumer. The comparisons exercise the public
layers together without importing any results from the producer as
expected observations.

In a separate temporary build, changing the common call recorder to use
the depth before the slot, collapsing calls by target or callbacks by
word, losing a restore, changing the site owner or dropping the final
instruction byte each broke a public comparison or a receiver assertion.
The [banked checks](banked-memory.md) likewise rejected a missing fetch
byte, a different TAM source and confusion of the two segment boundaries.
These are selected sensitivity checks. No runtime execution or exhaustive
proof of the whole implementation is claimed.
