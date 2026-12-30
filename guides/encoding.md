# Encode into caller storage

[API guide](../API.md) · [Profile capabilities and guarantees](../reference/encoding.md) · [Runnable example](../crates/arm7tdmi/examples/encode_into.rs)

Use `TypedIsa::encode_one` for an owned `InstructionBytes`. When filling
an existing buffer, import `InlineEncode`. Every workspace profile can
encode a placed instruction directly into your slice.

```rust
use arm7tdmi::{Arm7TdmiThumb as Thumb, ThumbInstruction};
use typed_isa_core::InlineEncode;

let call = ThumbInstruction::BranchLink { displacement: -6 };
let mut buf = [0xa5; 6];
let n = Thumb::encode_into(&call, &0x1002, &mut buf).unwrap().get();
assert_eq!(&buf[..n], &[0xff, 0xf7, 0xfd, 0xff]);
assert_eq!(&buf[n..], &[0xa5, 0xa5]);
```

The call occupies two Thumb halfwords. A two-byte destination gets
`EncodeIntoError::BufferTooSmall { needed: 4, available: 2 }`. The whole
slice is unchanged. At PC `0xffff_fffe` this instruction crosses the end
of the address space. The placement error takes priority even for a
zero-length destination.

## Append to a batch

Use `Thumb::with_encoded(&call, &pc, |bytes| batch.extend_from_slice(bytes))`
to append to a prepared `Vec<u8>`. Only a complete, validated instruction
reaches the callback. Reserve enough space for the batch beforehand if the
callback must also avoid allocation. The method returns the callback's
value on success. A failed instruction leaves previously appended ones in
place. Use the assembler for labels and whole-program checks.

## Encode without a position

For [profiles that support it](../reference/encoding.md), import
`UnplacedEncode` for `with_unplaced` and `encode_unplaced_into`. They check
the selected mode and operands. A later placement still needs its own
check. Use the placed methods for MIPS and PowerPC target fields.

Run both paths and the short-buffer example together.

```sh
cargo run --locked -p arm7tdmi --example encode_into
```
