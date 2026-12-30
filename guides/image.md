# Verify an installed image

[API guide](../API.md) · [Memory permissions](memory.md#check-memory-permissions) · [Image contracts](../reference/analysis/image.md)

## Compare the installed bytes

Use the same prepared inventory for the memory check and the comparison
with the final output. Keep the planned instructions and literal words
independent of the output you are checking.

```rust
let image = Image::<Cpu>::new(&code)
    .with_literals(&words)
    .with_regions(&regions)
    .prepare()?;
let facts = image.verify(entry, &registers, &inputs, &policy)?;
plan.audit(&original, &output)?;
image.check_output(&output, file_offset)?;
```

The [SH-4 example](../crates/program-analysis/examples/installed_image.rs)
has an eight-byte header. The pointer at CPU address `0x8010` occupies
file offsets `0x18..=0x1B`. The memory policy allows two buffers, while
the supplied pointer selects the first. The example builds three valid
write plans. Only the first installs the exact pointer used for analysis.

```sh
cargo run --locked -p program-analysis --no-default-features --features sh4 --example installed_image
```

Return `Some(offset)` for each logical CPU byte, including bank bits where
applicable. Return `None` for an unknown mapping. Inspect `OutputError` for
a missing or out-of-range offset, a collision, a byte mismatch or an
instruction that fails to decode exactly. Repeat [both output checks](../reference/analysis/image.md#installed-bytes)
on the bytes you will actually distribute if another writer changes them.

If a patch relies on a call or nested frame proof, also
[check its own inventory](installed-calls.md) against this same snapshot.
Two independently supplied bodies can have identical spans.

## Check storage aliases

Supply a [storage map](../reference/analysis/image.md#storage-aliases) when
different logical addresses can reach the same byte. For example, the
[MC68000 example](../crates/program-analysis/examples/checked_m68000_memory.rs)
declares two views of the same 16 MiB. A MOVEP.L at `0x01001000` writes
the first byte of code at `0x1000` through the second view.

```sh
cargo run --locked -p program-analysis --no-default-features --features m68000 --example checked_m68000_memory
```

1. Give each underlying storage space a stable `space` ID. Declare a
   `StorageWindow` for each contiguous logical view and the `offset` of its
   first byte in that space. A bank switch may require another map.
2. Call `image.map_storage(&windows, &policy)?` on the prepared inventory.
   Include every protected range, including unused literals and protected
   policy ranges. Overlapping logical windows are ambiguous.
3. Use `mapped.verify(entry, &registers, &inputs)?`. Each write still needs
   logical permission. Supply a mapping for every byte written. A
   `MappedError::Alias` identifies the instruction, operand, logical write
   address, protected address and owner of the protected byte.

An exception opens only its stated logical range. A write through another
view of that region fails. Ordinary reads still use the logical read policy.

## Check independent entries

Declare each way a routine can start. In the [SH-4 example](../crates/program-analysis/examples/installed_image.rs),
execution at `0x8000` loads R1 from the literal at `0x8010`. Starting at
`0x8002` skips the load, so this second case needs its own incoming R1.

```rust
let entries = [
    ImageEntry { point: entry, locations: &[pointer], inputs: &[] },
    ImageEntry { point: store, locations: &[pointer], inputs: &[(pointer, 0x8024)] },
];
let mapped = image.map_storage(&windows, &policy)?;
let report = mapped.verify_entries(&entries)?;
```

For a logical-only check, use `image.verify_entries(&entries, &policy)`.
Repeat the same point to check several sets of initial values. An empty
list fails. `EntryErrors::Failed` gives every failed case by its index
in `entries`. The verification returns a report only if all cases pass.

| Question | Report query |
| --- | --- |
| Which graph starts with my second set of inputs? | `&report.analyses()[1]` |
| Which required starting points did I omit? | `report.missing_points(&required)` yields indices into your independent list of full CPU points. Check required register bindings separately. |
| Which instruction indices did no graph visit? | `report.unreached_inputs()` |
| Where did propagation stop without a known continuation? | `report.opaque_exits()` |
| Which known points lie outside the inventory? | `report.external_exits()` |

An exit site names the entry case and the original instruction index.
After a delay slot, `slot_owner` names the transfer. Use the
[entry contract](../reference/analysis/image.md#independent-entries)
to distinguish graph coverage from independent starting conditions.

For Z80 LDIR followed by a store through DE, give each initial count its
own entry. Call `image.verify_repeat_entries(&entries, &policy)` to check
all copied bytes and each resulting DE. Inspect
`report.analyses()[i].blocks(j)` at the repeat's graph index. Use
`verify_guarded_entries` for conditional single-step accesses. Use
[`verify_guarded_repeat_entries`](../reference/analysis/guarded-repeats.md)
when a branch controls the repeat or tests its result.
See [per-entry analysis options](../reference/analysis/image.md#choose-the-per-entry-analysis)
for the complete checks and mapped forms.

## Require complete coverage

Use `verify_complete` when no instruction or boundary may be left
unchecked. Write the expected exits from the independent listing and
external contracts. For a call at input 0 with its slot at input 1, and
a separate post-call entry 1 ending in JR s0 at input 3 with slot 4,
the [Allegrex example](../crates/program-analysis/tests/image_completion.rs)
uses these rules.

```rust
use program_analysis::memory::{AllowedExit, ExitSite, ImageContract};

let exits = [
    (ExitSite { entry: 0, input: 1, slot_owner: Some(0) },
     AllowedExit::Call { target: callee, resume_entry: 1 }),
    (ExitSite { entry: 1, input: 4, slot_owner: Some(3) },
     AllowedExit::Indirect(IndirectTarget::Register(GeneralRegister::S0))),
];
let contract = ImageContract { exits: &exits, old_reads: &[] };
let report = image.verify_complete(&entries, &policy, &contract)?;
```

Use `mapped.verify_complete(&entries, &contract)` with an explicit storage
map. Include the first byte of each direct external destination in it.
You supply guarantees about indirect targets, callee effects and the
values available at each return entry. A call does not carry constants
from its caller into the continuation.

On PS1, inspect `facts.pending_reads()` for uses of an older value.
If that value is required by design, declare the precise entry and
`PendingRead { producer, input, location }` in `old_reads`. Its address
must still satisfy the memory policy. See the
[coverage and readiness contract](../reference/analysis/image.md#coverage-and-readiness).
