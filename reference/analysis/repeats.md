# Whole repeat instructions

Use [`memory::block::Block`](../../crates/program-analysis/src/memory/block.rs)
when the entry registers are known **before the first iteration**.
A loop header may also receive later iterations. Its merged values cannot
in general establish this precondition. The [ordinary graph check](memory.md)
reports unsupported repeat operands. For Z80 and W65C816, use
[whole instructions in a graph](#whole-instructions-in-a-graph) to
propagate the first arrival and legal exits separately.

Run [the example](../../crates/program-analysis/examples/checked_repeat.rs) with
`cargo run --locked -p program-analysis --example checked_repeat`.
It checks a Z80 copy that crosses zero, a denied final write and a search
whose first read is allowed but whose second read is forbidden.

| Constructor | Feature | Entry | Completion |
| --- | --- | --- | --- |
| `Block::z80` | `z80` | `Z80Entry { hl, de, bc }` | LDIR/LDDR exhaust BC. CPIR/CPDR allow any positive prefix ending on a match, or exhaustion. A search accepts unknown DE. |
| `Block::w65c816` | `w65c816` | `W65Entry { mode, c, x, y }` | MVN/MVP move C + 1 bytes. X and Y wrap at their effective width. DBR receives the destination bank. |
| `Block::huc6280` | `huc6280`, opt in | Eight-bit entry S | TII, TDD, TAI, TIA, TIN use the two immediate addresses and the length word. The three temporary saves and pulls use page $21. |

Pass the typed instruction as the first argument. A zero Z80 or Hudson count
means 65,536 iterations. A zero W65C816 C means one byte. C always includes
the B byte even under M8. An eight-bit index must be supplied in 0…255.
Port I/O and other instructions fail admission.

## Results

- `lengths()` contains legal completed counts without assuming memory
  contents. `exit(n)` returns register results only for such a count.
  These results exclude flags, data values and partial interruption.
- `step(i)` describes a zero-based payload iteration. The read occurs first.
  The first search read is mandatory. Subsequent reads are conditional.
  `events()` gives the entire longest sequence, including stack traffic.
- `source_ranges()` and `destination_ranges()` give sorted, disjoint sets of
  possible **payload** bytes. A stream occupies at most two intervals even
  across zero. A fixed destination occupies one byte regardless of count.
- `overlaps()` compares the payload sets. `first_dependency()` finds the
  earliest read of a byte already written and the first such writer.
  The intended save-to-pull pair is exempt. A payload reading a temporary
  save or overwriting a byte before its pull is reported. This is an
  ordering fact. The writes could store equal data.
- `verify_memory(&policy)` checks one-byte operations in order, including
  conditional reads. It reports the first failing event and [policy
  reason](../../crates/program-analysis/src/memory/policy.rs). Adjacent
  intervals may cover different bytes because each access is one byte.
  Permission and dependencies are separate questions.

Individual steps, ranges and exits take constant work. Logical event and dependency
scans use constant auxiliary storage and visit at most 131,078 byte events.
Permission checking additionally depends on the number of policy intervals.

## Whole instructions in a graph

Start with `RegisterAnalysis::analyze` or `analyze_with_inputs`. Call
`.with_repeats()?` to consume that analysis and recompute from its
independent entry. This returns a
[`RepeatAnalysis`](../../crates/program-analysis/src/memory/block/graph.rs).
The [example](../../crates/program-analysis/examples/checked_repeat.rs)
checks LDIR and the additional byte stored by the next instruction.

- Track both halves of Z80 HL and BC. Copies also need DE. For
  W65C816 track full C, X and Y at the selected width. Include DBR
  to use the destination bank at the next instruction.
- `blocks(i)` lists the distinct transfers at graph index `i`. Each
  needs known inputs at every arrival. An outer branch can start the
  operation again. Only the internal repeat edge is replaced.
- `values_before(i, location)` and `values_after(i, location)` report
  sorted distinct constants at whole instruction boundaries. Unknowns,
  untracked registers and invalid indices yield `None`. Use `ordinary()`
  to see the original graph and translate indices to inventory entries.
- `verify_memory(&policy)` checks every possible byte of every repeat and
  each ordinary access, including the continuation. On a repeat the
  operand index counts chronological byte events from zero. To protect
  the whole inventory use [image verification](image.md#whole-repeat-instructions).

A search admits every positive length through its limit. A search with
more than 256 possible lengths retains all read checks and forgets
the registers it may write. At joins, more than 256 distinct assignments
collapse to the constants on which they agree. Lost precision can prevent
a later access from resolving. No exit is discarded to fit the limit.
See [repeat graph verification](../../verification/repeat-graphs.md).

### Check a proposed invariant

For a whole-instruction graph `r`, export `let cert = r.certificate();`
and call `cert.check(r.ordinary(), &policy)?`. A `RepeatCertificate`
stores `states[i]` for graph index `i`. Each `RepeatState` is one
correlated assignment in the tracked-location order. A value of `None`
admits every word. The checker rederives all memory operations and
continuations. It accepts conservative widening only if every proposed
state still passes. A long search requires an arrival that covers all
written registers as unknown. The error uses original instruction indices.
See [proof obligations](../../verification/graph-certificates.md).

### Carry predicates through a repeat

Use [`with_guarded_repeats`](guarded-repeats.md) when a branch can skip
a transfer or test its result. It retains per-flag rows through ordinary
instructions and whole exits, with a separate certificate checker.

## Storage mirrors

Supply [fixed storage windows](image.md#storage-aliases) when different
logical byte addresses can name the same memory.

- `block.first_mapped_dependency(&windows)?` returns the earliest affected
  reader and first prior interfering writer in the same space at the
  same offset. Both events retain logical addresses. A HuC6280 pull
  expects its own save. Later saves to that byte can interfere as well
  as payload writes. Every potential event must map, even after the
  first conflict.
- `block.verify_mapped_memory(&windows, &policy)?` requires logical
  permissions, mapping of all events and protected regions, and no
  writes through a protected mirror. It grants no guarantee about
  dependencies. Include code and immutable data in `protected` as needed.
- With a [mapped image](image.md#whole-repeat-instructions), use
  `verify_repeats` to protect the inventory and `first_dependency` on
  each returned block to check reads against prior writes.

The dependency scan retains at most one payload writer per distinct
storage byte and three temporary saves. Window lookups and the writer
index use ordered searches. No storage is allocated for gaps.
See [mapped transfer verification](../../verification/mapped-transfers.md).

## Scope

Establish stable instruction bytes, uninterrupted execution and the
actual address mapping. Device effects and dynamic bank changes during
the transfer are outside the block model. Use the optional `huc6280`
feature for [page windows and transfers after TAM](banked-memory.md#blocks-after-tam).
For V30 and V30MZ see [segmented strings](segmented-strings.md).

See the [specification and verification domains](../../verification/repeats.md).
