# CPU Profile Semantics

Each row describes an exact CPU profile under the common [static semantics protocol](SEMANTICS.md).
Follow the crate name for its architecture rules or consult the
[Rust type index](guides/setup.md#choose-a-profile-type) for imports and register analysis support.
Console and game tools supply memory maps, executable regions, ABI conventions
and device behavior.

## Profile matrix

| Crate | Explicit protocol profiles | Required semantic context | Instruction extent | Serialization | Classification policy |
| --- | --- | --- | --- | --- | --- |
| <a name="w65c816"></a>[`w65c816`](reference/profiles/6502.md#w65c816) | four M/X width combinations | emulation/native state | variable, selected by opcode and M/X state | little-endian operands | Exact encoding |
| <a name="playstation-r3000a"></a>[`psx-r3000a`](reference/profiles/mips.md#playstation-r3000a) | PlayStation R3000A core, COP0, COP2 transfers, and GTE commands | none | 4 bytes | little-endian | Exact encoding |
| <a name="huc6280"></a>[`huc6280`](reference/profiles/6502.md#huc6280) | documented HuC6280 profile | T flag state | variable | little-endian operands | Selector classification |
| <a name="rp2a03"></a>[`rp2a03`](reference/profiles/6502.md#rp2a03) | documented and physically decoded RP2A03 selectors | none | variable | little-endian operands | Exact encoding |
| <a name="sh-2"></a>[`sh2`](reference/profiles/superh.md#sh-2) | SH-2 without SH-DSP or later extensions | none | 2 bytes | big-endian | Exact encoding |
| <a name="z80"></a>[`z80`](reference/profiles/z80.md#z80) | Zilog-documented profile | none | variable and prefix-based | little-endian operands | Strict decode only |
| <a name="sh-4"></a>[`sh4`](reference/profiles/superh.md#sh-4) | four FPSCR.PR/SZ profiles | SR.MD/RB and FPSCR.FR bank state | 2 bytes | little-endian | Exact encoding per FPSCR profile |
| <a name="mc68000"></a>[`m68000`](reference/profiles/m68000.md#mc68000) | Motorola MC68000 | active A7 stack bank | variable in 16-bit words | big-endian | Selector classification |
| <a name="nec-v30"></a>[`v30`](reference/profiles/x86.md#nec-v30) | native NEC V30 | interrupt-recognition state | variable and prefix-based | little-endian operands | Strict decode only |
| <a name="nec-v30mz"></a>[`v30mz`](reference/profiles/x86.md#nec-v30mz) | WonderSwan V30MZ subset | interrupt-recognition state | variable and prefix-based | little-endian operands | Strict decode only |
| <a name="sm83"></a>[`sm83`](reference/profiles/sm83.md#sm83) | Sharp SM83 | none | variable with a CB map | little-endian operands | Exact encoding |
| <a name="v810"></a>[`v810`](reference/profiles/v810.md#v810) | NEC V810 | none | 2 or 4 bytes | little-endian halfwords | Selector classification |
| <a name="arm7tdmi"></a>[`arm7tdmi`](reference/profiles/arm.md#arm7tdmi) | little-endian ARM and Thumb profiles | current processor mode | 4 bytes in ARM; 2 or 4 in Thumb | little-endian | Exact encoding in ARM; selector classification in Thumb |
| <a name="arm946e-s"></a>[`arm946e-s`](reference/profiles/arm.md#arm946e-s) | little-endian ARM and Thumb ARMv5TE profiles | current processor mode | 4 bytes in ARM; 2 or 4 in Thumb | little-endian | Exact encoding in ARM; selector classification in Thumb |
| <a name="tlcs-900h"></a>[`tlcs900h`](reference/profiles/tlcs900h.md#tlcs-900h) | Toshiba TLCS-900/H | current register bank | variable and map-prefix-based | little-endian operands | Strict decode only |
| <a name="vr4300"></a>[`vr4300`](reference/profiles/mips.md#vr4300) | Status.FR=0 and Status.FR=1 CPU/FPU profiles | none | 4 bytes | big-endian | Exact encoding per FR profile |
| <a name="gekko-and-powerpc-750cl"></a>[`powerpc-gekko-750cl`](reference/profiles/powerpc-gekko-750cl.md#gekko-and-powerpc-750cl) | IBM Gekko and PowerPC 750CL | none | 4 bytes | big-endian | Exact encoding per processor profile |
| <a name="intel-80386"></a>[`i386`](reference/profiles/x86.md#intel-80386) | code-16 and code-32 profiles | interrupt-recognition state and SS address size | variable and prefix-based | little-endian operands | Strict decode only |
| <a name="allegrex"></a>[`allegrex`](reference/profiles/mips.md#allegrex) | PSP Allegrex CPU, FPU, and VFPU | VFPU prefix state | 4 bytes | little-endian | Exact encoding |
| <a name="r5900"></a>[`r5900`](reference/profiles/mips.md#r5900) | PS2 EE CPU, multimedia, COP0, COP1, and VU0 macro mode | none | 4 bytes | little-endian | Exact encoding |

## Shared decisions

- <a name="register-jumps-with-a-discarded-link"></a>[Register jumps with a discarded link](reference/profiles/mips.md#register-jumps-with-a-discarded-link)
  across the MIPS profiles.
- [Entry-mode convergence](#entry-mode-convergence) across assemblers.

## Common profile requirements

Each profile design answers these questions.

- Which state selects instruction identity before decode?
- Which non-value semantic context selects physical storage or successor state?
- What constitutes a direct analysis point and an indirect code target?
- Which architectural storage locations can an instruction read or write?
- Which control transfers, delay slots, waits, stops, and profile exits exist?
- Which non-control references can placement resolve without runtime values?
- Can a rejected encoding be assigned an exact source extent?
- Which source-derived denominator proves semantic coverage?

Every profile implements the common byte and static semantics protocols.
The [matrix](#profile-matrix) uses the [rejected encoding policies](ISA.md#rejected-encoding-classification)
to describe how precisely a decoder classifies rejected input. Each policy
applies only within the declared processor and extension scope.

## Entry-mode convergence

[Explicit entry modes](reference/assembly.md#explicit-entry-modes) are an assembler capability
for known straight-line mode convergence. Profile-owned transitions determine
applicability; a shared result type does not establish it by itself.

| Profiles | Capability boundary |
| --- | --- |
| W65C816 | Implemented: REP/SEP can set M/X independently of incoming widths. Validation retains full E/M/X and refuses unknown successor modes. |
| SH-4 | FSCHG toggles SZ, preserving differences between incoming states. FPSCR loads yield unknown state. No supported straight-line convergence of distinct PR/SZ states is known from these static facts. |
| ARM7TDMI, ARM946E-S | ARM/Thumb interworking changes control and decoding, outside the straight-line rule. |
| i386 | Code-segment mode changes need descriptor/control context outside the fixed assembler code profile. |
| VR4300 | Status writes do not establish a known FR value through the current static semantics. |
| Allegrex, R5900, PSX R3000A, SH-2, HuC6280, RP2A03, Z80, SM83, V810, TLCS-900/H, MC68000, V30, V30MZ, Gekko/750CL | These assemblers have no declared varying entry decode mode to converge. VFPU prefixes, T, banks, privilege and interrupt context are not newly asserted by assembly. |

Only W65C816 currently exposes `declare_entry_modes` and `entry_modes`. If another
profile gains a sound applicable rule, it must use the common declaration/result
and failure meanings. This capability adds no runtime register-value propagation,
ABI assumptions, cross-object linking, or new encoding/semantic coverage claims.

## Cross-profile review gate

The profile implementations are accepted only after a workspace review confirms all of the following:

1. each profile uses the common result shape and names;
2. every direct successor analysis point preserves its architectural location, decode profile, and required semantic context;
3. profile-owned location and target types preserve architecture distinctions without changing common meanings;
4. partial registers, banks, stacks, and lanes have sound storage-overlap relations;
5. every typed form appears in a source-derived semantic denominator;
6. selector classification is not exposed as lossless full-instruction classification;
7. state transitions that make a successor point unknown fail closed at sequence boundaries;
8. existing profile-specific control-flow and register-write APIs are removed or become derived views in the same migration;
9. source-lowering and patch consumers use the common facts rather than matching a second private semantic table.

Any design amendment discovered during implementation invalidates this gate. The
review restarts from the common protocol and re-evaluates every profile section,
including profiles believed to be unaffected, before the implementation is accepted.
The review may reject the amendment and require the implementation to conform to the
prior design; adding a local paragraph or test is not a substitute.
