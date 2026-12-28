# Allegrex VFPU register views

[Allegrex profile](mips.md#allegrex) · [Register checks](../../verification/effects.md#allegrex-vfpu)

## Physical views

The [VFPU User’s Manual §§8.1 and 8.3](https://github.com/Decompollaborate/rabbitizer/files/11356333/VFPU-Users_Manual-English.pdf#page=58)
defines a scalar as `4 × bank + column + 32 × row`. A vector selects
a row or a column. Matrix operands name squares within a 4×4 block.
`Allegrex::storage_relation` compares occupied cells. It can return
`Same` for views with different component order.

| View | Example | Scalar registers in lane order |
| --- | --- | --- |
| Column | `C000.Q` | 0, 32, 64, 96 |
| Rotated column | `C002.Q` | 64, 96, 0, 32 |
| Rotated row | `R020.Q` | 2, 3, 0, 1 |

All 128 quad vector selectors have a mapping. Quad matrices have 16.
The six-bit vector field of quad memory transfers cannot name a rotated
quad. The [storage checks](../../verification/modes/vfpu_storage.rs)
test all three distinctions.

## Repeat instructions

Raw decoding, encoding and form selection retain register fields.
`Allegrex::semantics` and `Assembler::assemble` check the operands
independently of pending prefixes. See the
[repeat rules](https://github.com/Decompollaborate/rabbitizer/files/11356333/VFPU-Users_Manual-English.pdf#page=33)
and the [word examples](../../crates/allegrex/tests/vfpu_repeat.rs).

- VMMUL, VTFM, VHTFM, VCRSP.T and VQMUL.Q require the destination
  to be disjoint from both inputs. Two inputs may share cells. Check
  the full named VT for VHTFM even though its last coordinate is implicit.
- Other repeat operations allow the identical operand with the same
  direction and start. `VSIN.Q C000,C000` is valid, `VSIN.Q C000,C002` is
  not. VROT’s scalar input and VMSCL’s scalar factor cannot coincide
  with a vector or matrix destination.
- `SemanticError::VfpuRepeatOverlap` gives the conflicting views.
  `UnresolvedVfpuRepeatView` means a matrix selector has no specified
  physical view for a required check.
- [VHTFM2.P, VHTFM3.T and VHTFM4.Q](https://github.com/Decompollaborate/rabbitizer/files/11356335/VFPU-Instruction_Manual-English.pdf#page=153)
  (pp. 153, 155, 157) also prohibit VD 64–127, even with disjoint inputs.
  This yields `InvalidVhtfmDestination`.

These checks do not predict pipeline stalls or cache behavior. Assembly
does not establish an incoming prefix state. Supply it to static semantics.

## VMMUL

`VfpuOperands::ThreeMatrices::left` is the left matrix in
[Sony notation](https://github.com/Decompollaborate/rabbitizer/files/11356335/VFPU-Instruction_Manual-English.pdf#page=211)
(pp. 211, 213, 215). The VS field and `Location::VfpuMatrix` refer to the
transpose. `MatrixRegister::vmmul_transpose(size)` flips RXC and swaps
FSL with the high IDX bit for P and Q or the low IDX bit for T. This
keeps the same cells in the [register file](https://github.com/Decompollaborate/rabbitizer/files/11356333/VFPU-Users_Manual-English.pdf#page=13).
The operation is its own inverse. There is no scalar form.

| Instruction in Sony notation | VS view | Word |
| --- | --- | --- |
| `vmmul.p M100, M020, M200` | E020 | `0xF0086084` |
| `vmmul.p M100, M002, M200` | E002 | `0xF0082284` |

[PSPDEV GNU as](https://github.com/pspdev/binutils-gdb/blob/1bf9b3f9be9d82cc89374ca916cd4e8e6115dcf8/gas/config/tc-mips.c#L6978-L6982)
only flips RXC. To reproduce its bytes from a GNU left operand of index
`n`, use `MatrixRegister::new(n ^ 0x20)?.vmmul_transpose(size)?` as
`left`. For example, its M020 in the first row produces the second word.
[Tests](../../crates/allegrex/tests/vmmul.rs) check both the typed
operands and the physical cells read by each word.

## Memory and components

The documented store forms include SVL.Q and SVR.Q.
[Sony §2.4](https://github.com/Decompollaborate/rabbitizer/files/11356333/VFPU-Users_Manual-English.pdf#page=16)
withdraws LVL.Q and LVR.Q from the specification. The profile rejects both. [PSPDEV](https://pspdev.github.io/vfpu-docs/#lvlq)
also reports model-dependent FPU side effects for these loads. No
ordinary load or uniform register effect is assumed for those encodings.

Each [operand](../../crates/allegrex/tests/vfpu_views.rs) has its own shape.
Apply the destination mask to the scalar result of VDOT or the expanded
result of VH2F. VHDP and VHTFM supply the last coordinate implicitly.

## Condition selectors

[Sony VFPU User's Manual §2.6](https://github.com/Decompollaborate/rabbitizer/files/11356333/VFPU-Users_Manual-English.pdf#page=20)
defines six VFPU_CC bits. VCMP writes the active result bits and bits
4 and 5. `VfpuConditionBit` preserves all eight encodings on the wire.
Use `is_condition_bit()` to test whether a selector names storage.

- [BVF, BVFL, BVT and BVTL](https://github.com/Decompollaborate/rabbitizer/files/11356335/VFPU-Instruction_Manual-English.pdf#page=11)
  select one physical bit. Assembly and static semantics return
  `UnspecifiedBranchCondition` for 6 and 7.
- [VCMOVT/F](https://github.com/Decompollaborate/rabbitizer/files/11356335/VFPU-Instruction_Manual-English.pdf#page=58)
  use selector 6 to test the bit for each active lane. The manual gives
  no predicate for selector 7. This profile conservatively returns
  `UnspecifiedMoveCondition` for it. See also [PSPDEV](https://pspdev.github.io/vfpu-docs/).

The [selector products](../../verification/modes/vfpu_conditions.rs)
cover each branch displacement and all scalar through quad move register
pairs, including aliases. [Predicate tests](../../crates/allegrex/tests/vfpu_predicates.rs)
also check the assembler and whole-register overlap.
