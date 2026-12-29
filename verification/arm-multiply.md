# Thumb MUL before ARMv6

[ARM profiles](../reference/profiles/arm.md) · [Field checks](identity.md#field-models) · [Product values and flags](arm-results.md)

## Which registers may coincide?

[ARM DDI 0406C.d A8.8.115, p. A8-503](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=503)
gives the pre-v6 restriction for both T1 and A1. In Thumb T1 the low
three bits select the destination and one input, Rdm. Bits 5–3 select
the other input, Rn. When both fields name the same register the result
is architecturally unpredictable. The ARM7TDMI and ARM946E-S profiles
reject the instruction. A device might exhibit repeatable behavior.

| Word | Assembly | Decision on both profiles |
| --- | --- | --- |
| `4340`, `4352`, `436d` | Thumb squares in r0, r2, r5 respectively | Reject. Both fields name the same register. |
| `4348` | `muls r0, r1, r0` | Accept. The two registers can contain equal values. |
| `e0100091` | `muls r0, r1, r0` in ARM state | Accept. This is the ARM expansion of `4348`. |
| `e0010090` | `mul r1, r0, r0` in ARM state | Accept. Both inputs name r0 and the result goes to r1. |

The [earlier manual, A7.1.45](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=594)
names the Thumb fields Rd and Rm. Its ARM expansion places the distinct
input in bits 3–0. Comparing the destination against bits 11–8 instead
would reject the documented expansion.

## Reproduce with LLVM

Run these optional comparisons in a scratch directory. The normal tests
use the instruction diagrams and need no LLVM installation.

```sh
cat > square.ll <<'IR'
define i32 @square(i32 %x) {
  %p = mul i32 %x, %x
  ret i32 %p
}
IR
llc -O2 -mtriple=thumbv4t-none-eabi -mcpu=arm7tdmi -verify-machineinstrs \
    -filetype=obj square.ll -o square.o
llvm-objdump -d square.o
llvm-objcopy --dump-section .text=square.bin square.o
od -An -v -tx1 square.bin
```

LLVM 23.1.8 emitted `40 43 70 47` for ARM7TDMI and for
`thumbv5te-none-eabi -mcpu=arm946e-s` at each level from -O0 to -O3.
With two independent arguments at -O2 the product used `48 43`.
The same square on Cortex-M0 is outside the pre-v6 rule.

## Reproduce with Rust

In an empty directory with nightly-2026-09-28 and its rust-src component,
build only the library and its core dependencies.

```sh
mkdir src
cat > Cargo.toml <<'TOML'
[package]
name = "square"
version = "0.0.0"
edition = "2024"
[profile.release]
opt-level = 2
panic = "abort"
codegen-units = 1
TOML
cat > src/lib.rs <<'RS'
#![no_std]
#[unsafe(no_mangle)]
pub extern "C" fn square(x: u32) -> u32 { x.wrapping_mul(x) }
RS
cargo +nightly-2026-09-28 rustc -Zbuild-std=core --release --lib \
  --target thumbv4t-none-eabi -- --emit="obj=$PWD/square.o,llvm-ir=$PWD/square.ll" \
  -Cllvm-args=-print-after=finalize-isel -Cllvm-args=-print-after=virtregrewriter \
  -Cllvm-args=-filter-print-funcs=square
llvm-objdump -d square.o
```

[rustc d080e7dff](https://github.com/rust-lang/rust/tree/d080e7dff1b0fc54541545252818f8cccf995d05/src)
with LLVM 23.1.1 emitted `4340` at byte offset 4 of `.text.square` on
both Thumb targets. Its [tMUL definition](https://github.com/rust-lang/llvm-project/blob/1b9c0d5ff9bbe7634aead059efe6b11a7eeba145/llvm/lib/Target/ARM/ARMInstrThumb.td#L1247-L1259)
ties the last input to the output. The register allocator assigned r0
to all three operands. The [assembler constraint](https://github.com/rust-lang/llvm-project/blob/1b9c0d5ff9bbe7634aead059efe6b11a7eeba145/llvm/lib/Target/ARM/AsmParser/ARMAsmParser.cpp#L11282-L11289)
also accepts that assignment. For `armv4t-none-eabi` and `armv5te-none-eabi`,
[MULv5](https://github.com/rust-lang/llvm-project/blob/1b9c0d5ff9bbe7634aead059efe6b11a7eeba145/llvm/lib/Target/ARM/ARMInstrInfo.td#L4471-L4478)
marks the result early-clobber. The trace showed r1 as output and r0
as both inputs. The object contained `90 00 01 e0` at offset 8.
LLVM 23.1.8 objdump printed `<unknown>` for that ARM word with a v4T or
v5TE triple. Check the bytes and operand fields directly.

## A defined square with scratch space

If r1 is disposable, `lsls r1, r0, #0` followed by `muls r0, r1, r0`
encodes as `01 00 48 43`. This uses two extra bytes. Recheck placement
and register liveness before using it. The [zero shift](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=580)
preserves C and V. The [ADD #0 copy](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=589)
clears both. MUL sets N and Z from the product, preserves V and leaves C
unpredictable on ARMv4T or unchanged on ARMv5TE.

[Lean](lean/Proofs/ThumbMultiply.lean) proves the field correspondence
and the register result of the two defined instructions for any 32-bit
input. The theorem allows the scratch write and preserves other registers.
It makes no claim about flags, timing or the excluded instruction.
[Rust](compare/fields/arm_multiply.rs) checks both profiles and R0–R14
read/write sets. [Kani](kani/risc/arm.rs) uses the eight multiples of
nine in the six-bit operand field to challenge both ARM7TDMI codecs.
The [assembler tests](../crates/arm7tdmi/tests/thumb_operands.rs) also
check the error class and the exact bytes of a complete leaf function.

Ten isolated changes to operand admission, classification, field order
or register accesses triggered test failures. One swapped the source
and destination in both Thumb codecs. Its round trip preserved `4348`,
but it decoded the destination as r1 and encoded the intended pair as
`4341`. The independent comparison caught both discrepancies.
