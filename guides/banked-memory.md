# Check segments and page registers

[API guide](../API.md) · [Address rules](../reference/analysis/banked-memory.md) · [Memory policies](memory.md#check-memory-permissions)

Choose the coordinate system before granting a read or write. A file
offset, a CPU address and a byte in an installed memory chip can differ.

## V30 and V30MZ

In [the V30 example](../crates/program-analysis/examples/checked_v30_memory.rs)
a store through DS can touch code in CS. The image begins at `1000:0020`.
A word at `1001:000E` fits just below it. At `1001:000F` its second byte
overwrites the first instruction.

1. Decode with the exact CPU crate. Supply a segmented `CodeLocation` for
   each canonical instruction and the matching interrupt state at entry.
   For source bytes with a different encoding length, follow the
   [source extent procedure](analysis.md#place-code-and-declare-inputs).
2. Track the required word registers and segment registers. Seed complete
   words and DS, ES or SS with values up to `0xffff`. CS comes from placement.
3. Pass a policy in **20-bit bus addresses** to `Image::prepare()?.verify`
   on the chosen profile. Inspect `memory_cases(index)` for individual
   portions. A missing segment is an unresolved operand.
4. If the board mirrors bus addresses, pass its windows to `map_storage`
   and check the resulting image under that map.

```sh
cargo run --locked -p program-analysis --no-default-features --features v30 --example checked_v30_memory
cargo test --locked -p program-analysis --no-default-features --features v30mz --test v30_memory
```

## HuC6280

[The placed image](../crates/program-analysis/examples/checked_paged_image.rs)
executes LDA, TAM and STA. A store at `$4000` reaches bus `$68000` in bank
`$34`. Bank `$12` sends that same store to the first opcode at `$24000`.

1. Enable `huc6280`. Build `memory::huc6280::PageMap::new` with eight
   `Option<u8>` values in MPR order. Use `None` for unknown banks.
2. Prepare `Image::<HuC6280>::new(&code)` and call
   `verify_pages(entry, &registers, pages, &logical, &bus)`. Supply A,
   X, Y or S as `(RegisterLocation, u8)` pairs. The entry includes T.
   Declare the complete inventory and protected regions in the initial
   mapping. A new data page can be established by TAM before its first use.
3. Use `ordinary().graph().input_index(i)` to recover the original input
   for graph index `i`. Read `accesses(i)` for all required data pieces.
   `Fetch` identifies a changed instruction byte. `Missing` identifies
   an unknown data page. `Bus` and `Alias` distinguish a permission failure
   from a conflict with the original inventory.

For one block at a known mapping, use [the block example](../crates/program-analysis/examples/checked_huc6280_pages.rs).
Pass `pages.windows(space)` to the block checks. Include temporary stack
bytes. Keep the same space ID for every view of the same bus.

```sh
cargo run --locked -p program-analysis --no-default-features --features huc6280 --example checked_paged_image
cargo run --locked -p program-analysis --no-default-features --features huc6280 --example checked_huc6280_pages
```

The CPU bus is the last layer checked by `verify_pages`. Establish
cartridge mapping, device permissions, external exits, interrupt isolation
and the actual installed bytes separately.
