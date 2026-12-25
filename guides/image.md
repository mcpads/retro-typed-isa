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
