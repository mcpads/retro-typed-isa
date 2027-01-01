# Implicit reads and guarded writes

From the repository root, run one group while changing a profile.

```sh
verification/check.sh implicit sh4
```

Choose `w65c816`, `rp2a03`, `huc6280`, `sm83`, `arm`, `v810`, `sh4`,
`mips`, `powerpc`, `m68000`, `tlcs900h`, `x86`, `z80`, `sh2` or `psx`.
The command builds the shared comparison tool and its Lean input modules.
Only the selected producer and receiver run. For example, `sh4` runs
96 rows. Unknown groups and empty streams fail. Omitting the group runs
all rows below. The [effects target](effects.md) also checks the rest of
the effects and replays the proof modules. Full integration uses
`verification/check.sh compare`.

## How a row is checked

Each [input module](lean/EffectInputs/Implicit.lean) starts from raw
instruction fields and alternative execution paths. A path lists reads
and writes with no occurrence tags. A skipped instruction can still read
its predicate. [GuardedAccess](lean/Proofs/GuardedAccess.lean) proves
that the sorted output encodes an event as `Always` exactly when every
path has it, `Conditional` exactly when some paths have it and others
do not, and absent when no path has it. The path family is nonempty.
Read and write are different events even at the same address.

The [Rust receiver](compare/implicit/main.rs) enumerates the inputs again
and projects public semantic locations to the roles named by each module.
It compares the entire projected set, including unexpected uses and wrong
directions. Duplicate identical facts collapse. The SH-4 receiver also
checks multiplicity. The shared [row reader](compare/rows.rs) checks
the keys and end of the stream. Neither side reads the other's opcode
tables. A model can still omit a path or misinterpret a source. Lean
proves the classification and selected arithmetic properties. Agreement
with the Rust implementation is checked for the rows below.

## Scope of the 1,038 rows

| Profile | Rows | Inputs and selected observables |
| --- | ---: | --- |
| [W65C816](lean/EffectInputs/Implicit/Small.lean) | 70 | Five modes, near and long control, traps and XCE. [PBR, S, E, C and index high bytes](../reference/profiles/6502.md). |
| RP2A03 | 8 | [Stacked live bits](https://www.nesdev.org/wiki/Status_flags), SP, decimal and carry controls. |
| HuC6280 | 15 | [ADC, SBC and logic](https://raw.githubusercontent.com/MiSTer-devel/TurboGrafx16_MiSTer/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf#page=19) with T clear, set or unknown, binary and decimal paths. |
| SM83 | 17 | [Conditional calls and returns](https://rgbds.gbdev.io/docs/gbz80.7), both stack bytes, IME, pending enable and through-carry rotates. |
| [Z80](lean/EffectInputs/Implicit/Legacy.lean) | 30 | [Refresh, IFF1/2, LD A,I/R, DAA, carry and stack](https://www.zilog.com/docs/z80/um0080.pdf#page=32). The [RETI observation](https://deramp.com/downloads/mfe_archive/050-Component%20Specifications/Zilog/z80-documented.pdf#page=21) corroborates the IFF2 copy. |
| [ARM7TDMI and ARM946E-S](lean/EffectInputs/Implicit/Arm.lean) | 154 | [SWI, BKPT, MRC, BX, LDR, POP, QADD](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf#page=164) across seven modes. Test status, saved status and banked exception links, including debug override. |
| [V810](lean/EffectInputs/Implicit/Nec.lean) | 31 | [ECR halves, traps, division and RETI](https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=108) across four EP/NP states and unknown state. CAXI replacement input versus unconditional word store. |
| [SH-2](lean/EffectInputs/Implicit/Legacy.lean) | 10 | [MAC.W and MAC.L](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=209) with shared and distinct address registers, division, TAS.B, TRAPA and RTE. |
| [SH-4](lean/EffectInputs/Implicit/Cache.lean) | 96 | Two cache operations, all Rn and primary, banked or unknown GPR bank, PR=SZ=0. |
| [PSX R3000A](lean/EffectInputs/Implicit/Legacy.lean) | 10 | [TAR, Cause, EPC, BEV, RFE and REGIMM links](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/). Include taken and untaken delay-slot contexts. |
| [VR4300, R5900, Allegrex](lean/EffectInputs/Implicit/Mips.lean) | 71 | [COP0 and FPU paths](../reference/profiles/mips.md). Include both VR FR modes, LL/SC where present, EE DI/EI and PSP syscall code. |
| [Gekko and 750CL](lean/EffectInputs/Implicit/Power.lean) | 146 | [Conditional targets, selection and cache effects](../reference/profiles/powerpc-gekko-750cl.md), reservation, sticky SO and equal sources. |
| [MC68000](lean/EffectInputs/Implicit/Motorola.lean) | 66 | [DBcc, X and cumulative Z](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=194), division, privilege, vectors, stack banks and returns. |
| [TLCS-900/H](lean/EffectInputs/Implicit/Toshiba.lean) | 131 | [Six active bits and alternate F](../reference/profiles/tlcs900h.md), selector boundaries and five uses of all 16 condition codes. See the RCF source discrepancy there. |
| [V30, V30MZ and 80386](x86-status.md) | 183 | 80 shift cases, 21 PSW cases, 40 repeated comparisons, 22 Intel flag and 20 Intel memory or selector cases. |

## SH-4 cache returns

[OperandCache](lean/Proofs/OperandCache.lean) operates on a valid or
empty slot and its previous physical address. For each register and bank
the producer considers bypass, translated and untranslated accesses,
both write policies, clean and dirty tags, hits and two colliding tags.

- [TAS.B](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=422) returns a block exactly on a dirty hit.
  The returned block contains the byte. Invalidation also happens on a
  clean hit. The locked byte read and write remain unconditional.
- [MOVCA.L](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=368) stores a longword. A copy-back miss
  can [return a dirty line](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=89) without an incoming fill.
  The return address differs from the selected block. `two_victims`
  exhibits two possible addresses for one request under the default
  16 KiB direct mapping. The proof concerns physical addresses after
  translation. It does not establish a virtual-to-physical mapping.

[Call checks](../crates/program-analysis/tests/sh4_words.rs) deny the
scalar and block writes separately. A grant for every write still cannot
prove a displaced line disjoint from protected bytes.
[Alignment](../reference/analysis/bounds.md) requires every operand.
Ordinary load/store cache timing, actual tags and bus ordering are outside
the comparison.

## Negative controls

In isolated copies, replacing the RP2A03 ADC carry input with D, dropping
the HuC6280 ADC decimal input, making SM83 CALL NZ update SP unconditionally,
making DBF decrement conditional, and making ARM7TDMI SWINE always write
SPSR each broke its corresponding row. Removing the TAS.B return or
substituting the selected block for the MOVCA.L victim broke distinct
SH-4 rows. The comparisons check the affected role, direction and guard.
The regular target runs only the unmodified implementation.
