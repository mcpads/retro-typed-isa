# Whole repeat instructions

Use [`memory::block::Block`](../../crates/program-analysis/src/memory/block.rs)
when the entry registers are known **before the first iteration**.
A loop header may also receive later iterations. Its merged values cannot
in general establish this precondition. The [graph memory check](memory.md)
continues to report unsupported repeat operands.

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

Individual steps, ranges and exits take constant work. Event and dependency
scans use constant auxiliary storage and visit at most 131,078 byte events.
Permission checking additionally depends on the number of policy intervals.

## Scope

These are logical CPU addresses. Establish stable instruction bytes,
uninterrupted execution, address mapping, device effects and storage aliases
separately. In particular two different HuC6280 addresses may map to the same
physical byte. `huc6280` enables the block constructor only. It adds no
`RegisterProfile` or automatic whole-graph approval.

See the [specification and verification domains](../../verification/repeats.md).
