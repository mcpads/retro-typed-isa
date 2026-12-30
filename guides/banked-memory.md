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

## V30 strings

Use [`memory::strings::Repeat`](../crates/program-analysis/src/memory/strings.rs)
for a single repeated instruction. Call `v30` or `v30mz` with the state
before iteration zero. Provide CX and, when it is nonzero, DF and the
required segment and index registers. Inspect `lengths()`, `exit(n)` and
`events()`. In the [MOVSW example](../crates/program-analysis/examples/checked_v30_strings.rs),
`verify_memory` passes and `first_dependency()` finds a previous write
to the high byte of a later read.

To check subsequent instructions, use
`image.verify_strings(entry, &locations, &inputs, direction, &policy)`
on a prepared image. Pass `Some(Direction::Forward)` for known clear DF,
`Some(Direction::Backward)` for set DF or `None` for both. Track CX, SI,
DI and the segment registers you use. The [scan example](../crates/program-analysis/examples/checked_v30_string_graph.rs)
sets DF in the code and checks a store after JCXZ. Inspect `plans(i)`,
`branch_taken(i)` and `values_before(i, &location)` by graph index.
The [string reference](../reference/analysis/segmented-strings.md)
covers mapped writes, multiple entries and exit checks.

```sh
cargo run --locked -p program-analysis --no-default-features --features v30 --example checked_v30_strings
cargo run --locked -p program-analysis --no-default-features --features v30 --example checked_v30_string_graph
cargo run --locked -p program-analysis --no-default-features --features v30 --example checked_v30_string_certificate
```

[The certificate example](../crates/program-analysis/examples/checked_v30_string_certificate.rs)
uses two rows to cover REP MOVSB and the following store. The verifier
checks both DS reads around the offset wrap. Changing the proposed CX
or leaving DF unspecified on the checking side invalidates that proposal.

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

## Blocks and page certificates

For a block inside the image, supply S and include both logical and bus
grants for the temporary stack bytes. In the [TAM and TII example](../crates/program-analysis/examples/checked_paged_transfer.rs)
the final write at `$a001` hits a protected byte with bank 7 and avoids
it with bank 6. Use `check_pages` when you only need the verified register
analysis and want to stream a large transfer.

To check an independent proposal, build one `PageClaim` per incoming
graph point and pass `PageCertificate { states }` to
`image.check_page_certificate(entry, &registers, pages, &logical, &bus, &proposal)`.
The [hand-written proposal](../crates/program-analysis/examples/checked_page_certificate.rs)
shows a missing successor and an extra bank that needs another grant.
For a starting proposal, export `report.certificate()` from `verify_pages`
or use `PageCertificate::from_analysis(&analysis)` after `check_pages`.
Keep the original entry and policies when [rechecking](../reference/analysis/banked-memory.md#page-certificates).

```sh
cargo run --locked -p program-analysis --no-default-features --features huc6280 --example checked_paged_transfer
cargo run --locked -p program-analysis --no-default-features --features huc6280 --example checked_page_certificate
```

## Keep stack and page values together

In [this example](../crates/program-analysis/examples/checked_guarded_pages.rs),
one arm selects bank 2 with S=0 and the other selects bank 3 with S=255.
The flags agree at the copy. The ordinary analysis may pair bank 2 with
255, which would write a protected byte. The guarded check keeps both
actual pairs and admits the transfer.

1. Pass the same inputs as `verify_pages` to `verify_guarded_pages`.
2. Inspect `accesses(graph_index)` or use `check_guarded_pages` to
   obtain just the arrival certificate.
3. Check the proposed rows with `check_guarded_page_certificate`.
   Deleting either pair leaves a reachable edge uncovered.

```sh
cargo run --locked -p program-analysis --no-default-features --features huc6280 --example checked_guarded_pages
```
