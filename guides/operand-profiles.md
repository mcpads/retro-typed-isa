# Selecting an address model

[Cargo features](setup.md#select-cpu-profiles-for-program-analysis) · [Permission checks](memory.md#check-memory-permissions) · [Evidence and limits](../verification/operand-profiles.md)

Enable the CPU package as a feature of `program-analysis`. The six
packages below are opt-in. Keep the CPU, protocol and analysis crates at
the same revision. For example, to use just the 80386 in a local checkout
beside your project, use these dependencies.

```toml
[dependencies]
program-analysis = { path = "../retro-typed-isa/crates/program-analysis", default-features = false, features = ["i386"] }
i386 = { path = "../retro-typed-isa/crates/i386" }
typed-isa-core = { path = "../retro-typed-isa/crates/typed-isa-core" }
```

## Address inputs

Start with the exact placed instructions, analysis point and tracked
locations. Use `RegisterAnalysis::analyze_with_inputs` to inspect the
operands before changing any permissions. A load can make a register
unknown even when the read address is known.

| Feature | Supply | Example |
| --- | --- | --- |
| [`v810`](../reference/analysis/v810.md) | Integer registers. r0 is fixed. Effective halfword and word addresses lose low bits after displacement addition. | [Aligned ST.W and code overlap](../crates/program-analysis/examples/checked_v810_memory.rs) |
| [`tlcs900h`](../reference/analysis/tlcs900h.md) | The active bank when known and full pointer values. Apply permissions to the 24-bit bus. | [Conditional CALL and XSP](../crates/program-analysis/examples/checked_tlcs900h_memory.rs) |
| [`powerpc-gekko-750cl`](../reference/analysis/powerpc.md) | GPRs, relevant GQR and XER count. RA=0 can suppress a base. RB=0 reads r0. | [Paired-single transfer](../crates/program-analysis/examples/checked_powerpc_memory.rs) |
| [`i386`](../reference/analysis/i386.md) | Full GPR views, CS.D profile, SS.B and cached expand-up descriptors. Use `segments.operands` and `segments.verify_memory`. | [Indexed FS store and mirror](../crates/program-analysis/examples/checked_i386_memory.rs) |

## Wide registers

Both of these interfaces use `u32` entry facts, with different promises.

- [VR4300](../reference/analysis/vr4300.md) takes a complete sign-extended
  word. Leave a register unbound when the upper half is unknown. Choose
  FR=0 or FR=1. Inspect the [partial-store example](../crates/program-analysis/examples/checked_vr4300_memory.rs).
- [R5900](../reference/analysis/r5900.md) takes a four-byte physical view
  at byte offset 0 or 4. The low view gives the virtual address. Some
  word computations also require proof of sign extension from the upper
  view. See the [SQ example](../crates/program-analysis/examples/checked_r5900_memory.rs).

Use `memory_operands` for profile-specific resolution. A generic
`RegisterValue::access_span` uses unsigned 32-bit coordinates and cannot
supply these architecture-specific guarantees.

## Protecting the input

Use `Image::prepare` or [`prepare_i386`](../reference/analysis/i386.md#protect-a-segmented-image)
to bind the inventory. Compare installed bytes with `check_output`. Supply
stable storage windows to `map_storage` when two addresses can name the
same byte. Call `verify` with the independent entry. A successful permission
check covers the reachable modeled accesses. Account for opaque exits,
other entrances, external agents and devices separately.

Run an example from this repository with the matching feature.

```sh
cargo run --locked -p program-analysis --no-default-features --features i386 --example checked_i386_memory
cargo run --locked -p program-analysis --no-default-features --features powerpc-gekko-750cl --example checked_powerpc_memory
```
