# Decoding the first instruction

Choose the [profile and architectural location](../ISA.md#exact-bytes)
before interpreting a byte stream. For an instruction at that location
use the operation that fits how long you need its source.

| Need | Operation |
|---|---|
| Keep the typed instruction and exact source together | `TypedIsa::decode_one` |
| Inspect the prefix or retain just the instruction and length | `TypedIsa::with_decoded` |
| Compute static effects using the consumed extent | `StaticSemantics::decode_with_semantics` |

## Borrow the source

```rust
use arm7tdmi::{Arm7TdmiThumb, ThumbInstruction};
use typed_isa_core::TypedIsa;

let input = [0xff, 0xf7, 0xfd, 0xff, 0x00, 0x20];
let (op, used) = Arm7TdmiThumb::with_decoded(&input, &0x1002, |op, prefix| {
    (op, prefix.len())
}).unwrap();
assert_eq!(op, ThumbInstruction::BranchLink { displacement: -6 });
assert_eq!(&input[used..], &[0x00, 0x20]);
```

The callback gets the typed value by move and a nonempty, temporary
slice. Keep a length, a derived value or the instruction itself.
The call returns the callback result on success. A decoding error
preserves the profile's placement and input checks and skips the
callback. To require exactly one instruction, also compare the consumed
prefix to the entire input.

All 31 workspace profiles lend the original input prefix. Constructing
operands or reporting an error may still allocate. A downstream
implementation inherits a default that borrows the source reported by
its owned decoder. That default preserves compatibility and can allocate.
A profile can instead implement the borrowed operation directly and call
it from `decode_one` with `DecodedInstruction::from_slice`. Keep one
independent implementation to avoid recursion.

## Preserve the consumed length

For V30 and V30MZ the bytes `F3 F3 A5` include two prefix bytes and a
MOVSW. The typed instruction has one effective REP. The consumed length
is three even if its [new encoding](encoding.md) uses two bytes.
Advance over the consumed bytes and let the selected profile determine
the next architectural location. Keep any required mode transitions
explicit. See the [independent prefix tests](../verification/identity/inline.rs)
and the [source semantics contract](../ISA.md#analyze-source-bytes).
