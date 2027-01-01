# Use the crates in another project

[API guide](../API.md) · [Profile matrix](../PROFILE_SEMANTICS.md#profile-matrix) · [Place code](analysis.md#place-code-and-declare-inputs)

The [workspace](../README.md#crates) contains separate Cargo packages.
Add the [CPU profile](#choose-a-profile-type) and the crates whose APIs
you call directly. Use `typed-isa-core` for the shared traits and
`program-analysis` for register and routine checks. Rust imports use
underscores in place of hyphens.

## Local checkout

Run this in a POSIX shell at the repository root. It creates a new binary
in a temporary directory and runs the [single-instruction example](../API.md#decode-one-instruction) there.

```sh
repo="$PWD"
demo="$(mktemp -d)/isa-demo"
cargo new --bin --vcs none "$demo"
cp "$repo/crates/sm83/examples/placed_instruction.rs" "$demo/src/main.rs"
(
    cd "$demo"
    cargo add --path "$repo/crates/typed-isa-core"
    cargo add --path "$repo/crates/sm83"
    cargo run --locked
)
```

The new project is at `$demo`. For example, to try the buffer check there,
add the analysis crate and copy the example into its own Cargo target.

```sh
(
    cd "$demo"
    cargo add --path "$repo/crates/program-analysis"
    mkdir -p examples
    cp "$repo/crates/program-analysis/examples/checked_sm83_buffer.rs" examples/
    cargo run --locked --example checked_sm83_buffer
)
```

## Git tag

Use the same tag for the CPU and every directly imported crate. For
example, this selection builds [checked SH-2 calls](../reference/analysis/call-regions.md)
with just the SH-2 dependency and the shared protocol.

```toml
[dependencies]
sh2 = { git = "https://github.com/mcpads/retro-typed-isa.git", tag = "v1.0.0" }
program-analysis = { git = "https://github.com/mcpads/retro-typed-isa.git", tag = "v1.0.0", default-features = false, features = ["sh2-core"] }
```

When switching from a revision, replace `rev` with `tag` on all related
dependencies. Run `cargo check` to update the application lockfile and
`cargo tree -d` to check for duplicate packages. See the
[compatibility policy](../RELEASES.md#compatibility) before upgrading.

## Git revision

To pin the SM83 example's dependencies in a fresh project, run this
from the consuming project. Set `$repo` to the path of a local checkout
whose current commit is available on the remote.

```sh
url=https://github.com/mcpads/retro-typed-isa.git
rev=$(git -C "$repo" rev-parse HEAD)
cargo add --git "$url" --rev "$rev" typed-isa-core sm83
```

For the routine examples add `program-analysis` and the appropriate
CPU package, such as `sh4`, to that same command. Use a single source
and revision across the related packages. A trait from a path dependency
and one from a Git dependency can have different Cargo identities.

Commit the application's `Cargo.lock`. If Rust reports a missing trait
implementation for a profile you expect to work, check `cargo tree -d`
and the source entries in the lockfile for duplicate crate identities.

## Select CPU profiles for program-analysis

The [default features](../crates/program-analysis/Cargo.toml) select 12
CPU packages, including V30. Eight more are opt-in. Select
[`v810`, `tlcs900h`, `vr4300`, `r5900`, `powerpc-gekko-750cl` or `i386`](operand-profiles.md)
for the additional address models.
Enable `v30mz` or `huc6280` explicitly for [segment and page checks](banked-memory.md).
The latter includes [HuC6280 block transfers](../reference/analysis/repeats.md).

To use the [ARM7TDMI IRQ example](memory.md#arm7tdmi-conditional-accesses)
from a project beside this checkout, select the `arm7tdmi` feature.
It covers both ARM and Thumb. Keep the three dependencies on the same checkout or Git revision.

```toml
[dependencies]
program-analysis = { path = "../retro-typed-isa/crates/program-analysis", default-features = false, features = ["arm7tdmi"] }
arm7tdmi = { path = "../retro-typed-isa/crates/arm7tdmi" }
typed-isa-core = { path = "../retro-typed-isa/crates/typed-isa-core" }
```

Feature names match the [CPU packages](#choose-a-profile-type) that
implement `RegisterProfile`. Combine them as needed. `arm946e-s` also
enables `arm7tdmi` for its base instruction types. Likewise `v30mz` enables
`v30` for shared addressing types. With defaults disabled
and no CPU features, only the shared analysis APIs are available.

### SM83 with or without buffer routines

Keep `sm83` for existing consumers. It includes `sm83-core` and the
[buffer policies](sm83.md) for copies, fills, mappings, packing, counted
stores and scans. To supply all buffer checks in the caller, use the
smaller selection below. It retains register, memory, image, guarded
path, frame and byte and word routing checks, including
[`Proof::instructions`](../reference/analysis/sm83.md#sm83-call-frames).

```toml
[dependencies]
program-analysis = { path = "../retro-typed-isa/crates/program-analysis", default-features = false, features = ["sm83-core"] }
sm83 = { path = "../retro-typed-isa/crates/sm83" }
```

Both selections use the same CPU package. If another dependency enables
`sm83` in the same build, Cargo includes the buffer policies too.

### Calls and frames without routine policies

The same choice is available for `allegrex`, `psx-r3000a`, `sh2`, `sh4`,
`m68000` and `z80`. For example, a caller checking saved registers and
[stack arguments](../reference/analysis/calls.md#stack-ownership-and-peak-depth)
with `calls::verify_sh2_with_literals` can use

```toml
[dependencies]
program-analysis = { path = "../retro-typed-isa/crates/program-analysis", default-features = false, features = ["sh2-core"] }
sh2 = { path = "../retro-typed-isa/crates/sh2" }
```

Run the [displaced access checks](../crates/program-analysis/tests/sh2_stack.rs)
from this repository with

```sh
cargo test --locked -p program-analysis --no-default-features --features sh2-core --test sh2_stack
```

The [policy table](../reference/analysis/policies.md#choosing-features)
lists the extra APIs each CPU name enables. The `-core` selection changes
what is compiled inside `program-analysis`. For the same CPU it uses the
same dependency packages.

### Check the dependency graph

From this repository, check one profile in isolation and run its example.

```sh
cargo tree --locked -p program-analysis --no-default-features --features arm7tdmi -e normal,build
cargo run --locked -p program-analysis --no-default-features --features arm7tdmi --example checked_arm7_memory
```

The only ISA workspace packages in that tree should be `program-analysis`,
`arm7tdmi` and `typed-isa-core`. In a consuming project, run
`cargo tree -e features -i program-analysis` to find other dependencies
that enable profiles. [Cargo combines features](https://doc.rust-lang.org/cargo/reference/features.html#feature-unification)
across dependencies, so a workspace build that includes `checked-trampoline`
can enable the defaults again.

## Find signatures and run the examples

From the workspace root, build the local API reference and test its examples.

```sh
cargo doc --locked --workspace --no-deps
cargo test --locked --workspace --doc
```

To run just the analysis examples in Rustdoc, use the package name.

```sh
cargo test --locked -p program-analysis --doc
```

Open `target/doc/typed_isa_core/index.html` for the protocol or
`target/doc/program_analysis/index.html` for the checks. A custom
`CARGO_TARGET_DIR` replaces `target`. In Rustdoc, open a trait's
*Implementors* section to see which profiles support it. For example,
the selected CPU features determine which implementations of
[`RegisterProfile`](../crates/program-analysis/src/lib.rs) appear.
Add `--all-features` to see the full list.

CI asks Rustdoc to resolve links between items in the analysis API with
all profiles enabled. A broken link fails this command. The check covers
item names and paths, leaving the meaning of the prose to review.

```sh
RUSTDOCFLAGS="-D rustdoc::broken_intra_doc_links" cargo doc --locked --no-deps --all-features -p program-analysis
```

Most examples check a valid input first, then deliberately change it.
A diagnostic printed by an example can be the expected rejection. The
example exits successfully only if its assertions hold.

## Choose a profile type

All of these types implement `TypedIsa` and `StaticSemantics`.
Choose one type for the mode at the instruction being checked. Consult
the [profile matrix](../PROFILE_SEMANTICS.md#profile-matrix) for the
additional state to supply at the analysis point. For example, an SH-4
profile selects PR and SZ, while its analysis point supplies bank state.

| Cargo package | Rust imports after `use` | Analysis feature |
| --- | --- | --- |
| [`allegrex`](../reference/profiles/mips.md#allegrex) | `allegrex::Allegrex` | Default |
| [`arm7tdmi`](../reference/profiles/arm.md#arm7tdmi) | `arm7tdmi::{Arm7TdmiArm, Arm7TdmiThumb}` | Default |
| [`arm946e-s`](../reference/profiles/arm.md#arm946e-s) | `arm946e_s::{Arm946EsArm, Arm946EsThumb}` | Default |
| [`huc6280`](../reference/profiles/6502.md#huc6280) | `huc6280::HuC6280` | Opt in |
| [`i386`](../reference/profiles/x86.md#intel-80386) | `i386::{I386Code16, I386Code32}` | Opt in |
| [`m68000`](../reference/profiles/m68000.md#mc68000) | `m68000::Mc68000` | Default |
| [`powerpc-gekko-750cl`](../reference/profiles/powerpc-gekko-750cl.md#gekko-and-powerpc-750cl) | `powerpc_gekko_750cl::{PowerPcGekko, PowerPc750Cl}` | Opt in |
| [`psx-r3000a`](../reference/profiles/mips.md#playstation-r3000a) | `psx_r3000a::PsxR3000A` | Default |
| [`r5900`](../reference/profiles/mips.md#r5900) | `r5900::R5900` | Opt in |
| [`rp2a03`](../reference/profiles/6502.md#rp2a03) | `rp2a03::Rp2A03` | Default |
| [`sh2`](../reference/profiles/superh.md#sh-2) | `sh2::Sh2` | Default |
| [`sh4`](../reference/profiles/superh.md#sh-4) | `sh4::{Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1}` | Default |
| [`sm83`](../reference/profiles/sm83.md#sm83) | `sm83::Sm83` | Default |
| [`tlcs900h`](../reference/profiles/tlcs900h.md#tlcs-900h) | `tlcs900h::Tlcs900H` | Opt in |
| [`v30`](../reference/profiles/x86.md#nec-v30) | `v30::V30` | Default |
| [`v30mz`](../reference/profiles/x86.md#nec-v30mz) | `v30mz::V30Mz` | Opt in |
| [`v810`](../reference/profiles/v810.md#v810) | `v810::V810` | Opt in |
| [`vr4300`](../reference/profiles/mips.md#vr4300) | `vr4300::{Vr4300Fr0, Vr4300Fr1}` | Opt in |
| [`w65c816`](../reference/profiles/6502.md#w65c816) | `w65c816::{W65C816M8X8, W65C816M8X16, W65C816M16X8, W65C816M16X16}` | Default |
| [`z80`](../reference/profiles/z80.md#z80) | `z80::Z80` | Default |

Each of these 31 types provides `RegisterProfile` and `MemoryProfile`
when enabled. Track only the locations the selected profile supports.
An unsupported or unresolved operand cannot pass the ordinary memory
policy. [Guards](../verification/guarded-coverage.md), calls, frames and
image placement have separate requirements.
