# CPU Profile Semantics

This document applies the common [static semantics protocol](SEMANTICS.md) to every CPU profile in the workspace. It records architecture-specific design decisions without redefining the common concepts.

The unit of ownership is an exact CPU protocol profile, not a console. A console or game consumer supplies memory maps, executable-region ownership, ABI conventions, and device behavior outside the CPU architecture.

## Common profile requirements

Every profile design answers the same questions:

- Which state selects instruction identity before decode?
- Which non-value semantic context selects physical storage or successor state?
- What constitutes a direct analysis point and an indirect code target?
- Which architectural storage locations can an instruction read or write?
- Which control transfers, delay slots, waits, stops, and profile exits exist?
- Which non-control references can placement resolve without runtime values?
- Can a rejected encoding be assigned an exact source extent?
- Which source-derived denominator proves semantic coverage?

The classification policy names below use the definitions in [Rejected encoding classification](ISA.md#rejected-encoding-classification). Every profile in the matrix implements the common byte and static-semantics protocols. The policy column states the implemented rejected-encoding boundary; it does not widen the profile beyond its declared processor and extension scope.

## Profile matrix

| Crate | Explicit protocol profiles | Required semantic context | Instruction extent | Serialization | Classification policy |
| --- | --- | --- | --- | --- | --- |
| `w65c816` | four M/X width combinations | emulation/native state | variable, selected by opcode and M/X state | little-endian operands | Exact encoding |
| `psx-r3000a` | PlayStation R3000A core, COP0, COP2 transfers, and GTE commands | none | 4 bytes | little-endian | Exact encoding |
| `huc6280` | documented HuC6280 profile | T flag state | variable | little-endian operands | Selector classification |
| `rp2a03` | documented and physically decoded RP2A03 selectors | none | variable | little-endian operands | Exact encoding |
| `sh2` | SH-2 without SH-DSP or later extensions | none | 2 bytes | big-endian | Exact encoding |
| `z80` | Zilog-documented profile | none | variable and prefix-based | little-endian operands | Strict decode only |
| `sh4` | four FPSCR.PR/SZ profiles | SR.MD/RB and FPSCR.FR bank state | 2 bytes | little-endian | Exact encoding per FPSCR profile |
| `m68000` | Motorola MC68000 | active A7 stack bank | variable in 16-bit words | big-endian | Selector classification |
| `v30` | native NEC V30 | interrupt-recognition state | variable and prefix-based | little-endian operands | Strict decode only |
| `v30mz` | WonderSwan V30MZ subset | interrupt-recognition state | variable and prefix-based | little-endian operands | Strict decode only |
| `sm83` | Sharp SM83 | none | variable with a CB map | little-endian operands | Exact encoding |
| `v810` | NEC V810 | none | 2 or 4 bytes | little-endian halfwords | Selector classification |
| `arm7tdmi` | little-endian ARM and Thumb profiles | current processor mode | 4 bytes in ARM; 2 or 4 in Thumb | little-endian | Exact encoding in ARM; selector classification in Thumb |
| `arm946e-s` | little-endian ARM and Thumb ARMv5TE profiles | current processor mode | 4 bytes in ARM; 2 or 4 in Thumb | little-endian | Exact encoding in ARM; selector classification in Thumb |
| `tlcs900h` | Toshiba TLCS-900/H | current register bank | variable and map-prefix-based | little-endian operands | Strict decode only |
| `vr4300` | Status.FR=0 and Status.FR=1 CPU/FPU profiles | none | 4 bytes | big-endian | Exact encoding per FR profile |
| `powerpc-gekko-750cl` | IBM Gekko and PowerPC 750CL | none | 4 bytes | big-endian | Exact encoding per processor profile |
| `i386` | code-16 and code-32 profiles | interrupt-recognition state and SS address size | variable and prefix-based | little-endian operands | Strict decode only |
| `allegrex` | PSP Allegrex CPU, FPU, and VFPU | VFPU prefix state | 4 bytes | little-endian | Exact encoding |
| `r5900` | PS2 EE CPU, multimedia, COP0, COP1, and VU0 macro mode | none | 4 bytes | little-endian | Exact encoding |

## W65C816

**Profile boundary and state.** Instruction length is selected by the four accumulator/index-width profiles. Emulation/native state is separate required semantic context even when emulation instruction lengths equal the M8/X8 profile. REP and SEP can produce known successor width state; XCE, PLP, and RTI require source-proven successor state or make subsequent semantic analysis unavailable.

**Code locations and targets.** A direct code location contains a program bank and 16-bit program counter. Sequential analysis may not silently cross a program-bank boundary. Direct branch targets remain in the current program bank; long calls and jumps may select another bank. Indirect targets retain the pointer addressing form and whether the instruction preserves or replaces the program bank.

**Locations and flow.** The location vocabulary covers the accumulator halves, X, Y, direct-page register, stack pointer, data and program banks, processor-status fields, and symbolic memory. It records implicit stack accesses, block-move updates, and direct-page/index updates. Flow distinguishes conditional branches, BRL/BRA, near and long calls, direct and indirect jumps, dedicated RTS/RTL/RTI forms, BRK/COP traps, WAI as a wait, and STP as a stop.

`RegisterLocation::XHigh` and `YHigh` overlap their respective full registers
and are disjoint from the low bytes. A native SEP selecting eight-bit indexes
forces both high bytes to zero even when they already hold zero. REP can widen
the registers without restoring those bytes. Native PLP and RTI report
conditional high-byte writes because the stacked X bit is unknown. Native XCE
can enter emulation depending on carry and reports the same conditional writes.
See the [WDC datasheet, §2.7](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=7)
and [mode changes](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=51).

**References and classification.** Relative code targets resolve within the program bank. Long absolute operands produce static references directly. Bank-relative and direct-page operands remain symbolic ISA accesses unless a separate value-analysis layer proves the required architectural base. All opcode selectors belong to the profile, and explicit width state determines assigned instruction extent. Truncation or unavailable width state remains an error.

The pointer fetch and the operand can use different banks. The short
indirect data forms `(d)`, `(d,X)`, `(d),Y` and `(d,S),Y` read DBR.
PEI and long indirect data forms do not. For JMP and JSR `(a,X)`, the
[WDC cycle table, cases 2a/2b](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=36)
places both pointer reads in PBR. This conflicts with the bank-zero
wording in §3.5.2. The [programming manual](https://nuclear.mutantstargoat.com/articles/snes_notes/refs/65816_prog_man.pdf#page=177)
agrees with the cycle table. Non-indexed indirect control pointers
produce a bank-zero read when the full pointer fits. At the bank edge
the symbolic pointer retains its width. Long data accesses wrap in
24 bits and split references at the top of the address space.

BRK and COP reference their two-byte vectors. The nominal resume point
assumes an unmodified frame and RTI in the vector bank. Native interrupts
save PBR. Emulation interrupts clear it without saving it. Long calls also
read PBR for the stack. The transfer tests check [§7.20](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=53)
using only source bits that can reach the destination. For example, an
M8/X16 TAX depends on the hidden B byte. MVN/MVP always use the full
accumulator for the count and use the selected width for X and Y.
See the [bank and width cases](crates/w65c816/tests/bank_dependencies.rs).

**Semantic gate.** The source denominator covers all 256 selectors in every width profile, emulation-specific effects, status-width transitions, stack-width behavior, and every addressing-mode side effect.

**Assembly entry checks.** The assembled program retains the full `CpuMode`
used to lower each instruction. `instruction_modes()` aligns with the spans and
`instructions_with_modes()` pairs them directly. `instruction_width_states()`
remains a projection onto M/X. `entry_modes()` separately records validated sets
of allowed arrivals. `semantics_at(instruction, location, mode)` dispatches to
the exact width profile with the supplied E state. `AssembledProgram::analyze()`
uses each recorded lowering mode. A different admitted arrival at the same
address still differs from the recorded point in the
[sequence analysis](SEMANTICS.md#sequence-analysis).
A label before a mode assumption binds the following instruction's actual
declared mode. The direct-action rules are shared with static semantics. A final
span ending at the program-bank boundary needs no subsequent sequential point;
the assembler uses the architectural 16-bit PC-relative base for its direct
action. Both `semantics_at` and `analyze` require a representable sequential
point and report `CrossesProgramBank` for that final span.
Explicit `declare_entry_modes` prologues validate all
admitted full modes through the emitted bytes and existing static semantics,
including ordinary fallthrough up to the named settlement instruction. REP/SEP
can establish M/X; E remains unchanged. The check refuses differing instruction
extent or static effects, intervening control, unknown mode, and a mismatched
settlement state. Unannotated entries still require equality. Global fallthrough
assumptions and callee return state remain outside the check; see
[local direct control](ISA.md#local-direct-control) and
[explicit entry modes](ISA.md#explicit-entry-modes).

## Register jumps with a discarded link

PSX R3000A, both VR4300 FR profiles, Allegrex and R5900 encode the
destination register of JALR independently of its source. Writing GPR
zero discards the link. JALR to zero has the indirect target and slot
of JR with no return edge. Its form and bytes still identify JALR.
Every writable destination retains the architectural return site,
independently of which register an ABI expects. See the
[VR4300 JALR description](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=437).
Other profiles use a fixed return location, stack, or a separate link
selector. Their transfers do not name a discardable link register.

## PlayStation R3000A

**Profile boundary and state.** `PsxR3000A` covers the declared MIPS I integer core, PlayStation COP0 forms, COP2 transfers and memory operations, and documented GTE commands. It has no implicit decode mode. A direct code location is an aligned 32-bit virtual address.

**Locations and flow.** Locations cover each GPR, HI, LO, implemented COP0 registers and status fields, GTE data and control registers, and symbolic memory. Register zero never reports an architectural write. Loads, unaligned merge operations, link instructions, multiply/divide results, and every GTE command include their implicit accesses. Flow distinguishes branches, jumps, link-producing transfers, SYSCALL and BREAK traps, and their mandatory delay slots. `JR $ra` remains an indirect jump; an ABI convention does not turn it into a dedicated return instruction.

**References and classification.** Placed branch and jump targets are code targets. Base-plus-offset memory operands remain symbolic ISA accesses; a separate value-analysis layer may refine them. Every 32-bit word receives an exact profile classification; reserved fields and out-of-profile selectors preserve the four source bytes only in the non-executable classification result.

**Unaligned transfers.** [IDT SWL/SWR](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=284)
and the [PSX-SPX byte tables](https://psx-spx.consoledev.net/cpuspecifications/#unaligned-loadstore-details)
select bytes within one little-endian word. LWL/SWL include the word start
through the effective byte. LWR/SWR include that byte through the word end.
`MemoryLocation::merge` now carries `Option<MergeSide>`. Use `.is_some()`
for the old Boolean test. `byte_len` remains the operand width.
`resolve(base_value)` returns the actual transferred interval. Zero-based
references use this interval. Relative overlap uses all four possible base
residues and returns unknown on disagreement. A partial load depends on
the prior destination. Stores have no architectural read of adjacent
bytes. This model does not predict bus cycles or device effects.

**GTE registers.** [PSX-SPX GTE](https://psx-spx.consoledev.net/geometrytransformationenginegte/)
describes SXYP, the IRGB/ORGB color conversion, and LZCS/LZCR. COP2
transfers report backing registers. The encoded port remains in the
instruction. SXYP reads SXY2 and pushes the FIFO on write. Both color
ports read IR1 through IR3. Only IRGB writes them. LZCS updates LZCR.
Writes to ORGB and LZCR leave the data registers unchanged. NCS/NCT
copy RGBC.CODE. MVMVA matrix 3 depends on RGBC, IR0, RT13 and RT22.
These are dependencies, with no coprocessor timing or flag-value proof.

**Semantic gate.** Independent entries cover the MIPS core, COP0, COP2 transfer, and every documented GTE command. [BLTZAL and BGEZAL](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/) compare the incoming source and write PC + 8 to `$ra` on both paths, as in [IDT R30xx table 2.6b](https://stuff.mit.edu/afs/sipb/contrib/doc/specs/ic/cpu/mips/r3051.pdf#page=34). The gate includes these unconditional writes, delay-slot behavior, merge-load read-modify-write effects, and GTE accumulator and flag effects rather than inferring them from operand names.

## HuC6280

**Profile boundary and state.** `HuC6280` models only selectors assigned by the processor software manual. The architectural code location is a 16-bit CPU address; physical ROM mapping through memory-page registers is consumer context rather than a fabricated code address. T flag state is required semantic context because it redirects the affected accumulator operations to zero-page storage through X.

**Locations and flow.** Locations cover A, X, Y, stack pointer, status fields including the HuC6280 T behavior, memory-page registers, speed-control state, symbolic memory, and immediate I/O-port destinations. SET produces a known T-state successor; affected ALU forms use the context-selected accumulator or zero-page-X storage and clear T according to the source rule. Addressing modes contribute index and stack reads, while TMA/TAM and block transfers expose their implicit register and memory accesses. Flow covers conditional and unconditional branches, calls, direct and indirect jumps, dedicated returns and RTI, and the BRK trap boundary.

**References and classification.** Resolved branch and call destinations are control targets. Absolute data operands and block-transfer source and destination operands form static references when their immediate addresses establish them. The 22 manual-undefined selector bytes have a source classification, but the manual does not assign them an instruction extent; they therefore remain selector classifications rather than lossless stream units.

**Semantic gate.** The manual's 234 assigned selectors are the denominator. The gate separately covers MPR operations, T-mode effects, block-transfer updates, and every addressing-mode memory access.

## RP2A03

**Profile boundary and state.** `Rp2A03` includes all 256 selectors physically decoded by the processor, retaining unofficial selector identity. Documented and unofficial behavior require separate source attribution. A direct code location is a wrapping 16-bit CPU address.

**Locations and flow.** Locations cover A, X, Y, stack pointer, individual status fields, and symbolic memory. Read-modify-write selectors, stack operations, and unofficial combined operations report all component accesses. Flow covers branches, JSR, direct and indirect JMP, dedicated RTS and RTI forms, the BRK trap boundary, and KIL as a stop.

BRK encodes one selector byte. Its resume address is PC + 2 modulo 65536
after the skipped signature byte, and the vector is read at $FFFE.
The [NMOS boundary tests](crates/rp2a03/tests/nmos_boundaries.rs) also cover
the old accumulator dependency of unstable immediate LXA and XAA.

**References and classification.** Resolved branch, jump, and call destinations are control targets. Absolute data operands and statically located pointer bytes form static references. For JMP ($xxFF) and ($FF),Y, two single-byte reads describe the [NMOS page wrap](https://www.nesdev.org/wiki/Errata). Other fixed pointers use a single two-byte reference. An indirect read-modify-write fetches its pointer once. The data address and indirect destination remain symbolic. Because every physical selector is typed and its operand extent is determined by the selected form, complete input has an exact encoding classification and truncation remains an error.

**Semantic gate.** The gate partitions documented and unofficial selectors, uses source-bound silicon findings for the latter, and verifies effects for every physical selector rather than reusing the production opcode table as its denominator.

## SH-2

**Profile boundary and state.** `Sh2` covers the fixed-width SH-2 profile and excludes SH-DSP and later SuperH forms. A code location is an aligned 32-bit address.

**Locations and flow.** Locations cover R0-R15, SR fields, GBR, VBR, MACH, MACL, PR, and symbolic memory. Pre-decrement, post-increment, MAC address updates, implicit R0 operands, and trap or exception stack updates are first-class accesses. Flow covers conditional branches with and without delayed execution, BRA/BSR, BRAF/BSRF, JMP/JSR, dedicated RTS and RTE forms, the TRAPA synchronous boundary, SLEEP as a wait, and the architecture's illegal delay-slot rules.

**References and classification.** PC-relative loads and MOVA produce static references under the architecture's alignment rules. Direct branches and linked transfers produce code targets. Every 16-bit word has an exact assigned-or-reserved classification, while placement errors remain errors.

**Semantic gate.** The manual instruction list supplies the form denominator and independent access facts. The gate includes every implicit register update and delay-slot restriction; an exhaustive match over the production instruction enum is only an implementation check.

## Z80

**Profile boundary and state.** `Z80` contains documented Zilog encodings and excludes redundant prefixes and undocumented silicon behavior. A code location is a wrapping 16-bit address.

**Locations and flow.** Locations cover the primary and alternate register banks, index registers and halves where documented, SP, I, R, interrupt state, status fields, symbolic memory, and the I/O port space. Aliased register pairs are views over their physical byte locations rather than independent storage. Flow covers direct and relative conditional transfers, register-indirect jumps, calls, restart-vector calls, conditional returns, RETI/RETN, and HALT as a wait.

**References and classification.** Immediate memory and port operands form static references; register-indirect operands remain symbolic accesses. Prefix sequences are variable length, and a rejected or redundant prefix sequence has no general architecture-defined recovery extent. The public profile therefore remains strict-decode-only even though selector namespaces have independent coverage tests.

**Semantic gate.** The Zilog instruction tables provide the denominator for base, CB, ED, DD, FD, DDCB, and FDCB namespaces. The gate explicitly covers alternate-bank exchanges, implicit flag and interrupt-state accesses, and prefix-selected register substitution.

## SH-4

**Reserved state and slots.** The [SH-4 Software Manual, FPSCR](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=37)
reserves PR=SZ=1. This explicit input still identifies non-F-group
instructions, including a load that restores FPSCR. An F-group word in
that state retains its raw word only in the rejected classification.
Neither a typed operation from another profile nor a correctly aligned
address establishes defined FPU behavior. The
[slot illegal instruction list](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=130)
also prohibits both register and post-increment loads of SR in any delay
slot. The unconditional slot check does not prove execution privilege.

**Profile boundary and state.** The four `Sh4Pr*Sz*` profiles make FPSCR.PR and FPSCR.SZ part of instruction identity. SR.MD/RB and FPSCR.FR are required semantic context because they select physical general and floating-register banks without changing instruction extent. A code location is an aligned 32-bit address. FSCHG and FRCHG produce known state transitions; a general SR, RTE, or FPSCR write makes the successor profile or bank context unavailable unless the written state is independently established. An uncomposed delay slot preserves the known context at its entry but leaves post-slot FPSCR and floating-bank context unknown because permitted slot instructions can change them. An RTE slot starts with unknown general-register bank context because its instruction executes using the SR restored from SSR.

**Locations and flow.** Locations cover physical general and banked registers, SR fields, GBR, VBR, SSR, SPC, SGR, DBR, MACH, MACL, PR, FPSCR fields, FPUL, scalar, double, extended, pair, and vector floating registers, plus symbolic memory. Physical R0-R7 bank selection and FR/XF overlap are resolved from explicit context or conservatively unioned when the context is unknown. Flow uses the same SuperH transfer and delay-slot concepts as SH-2 while retaining SH-4-specific trap, exception-return, wait, and state locations.

**Register and memory identity.** The [SH-4 Software Manual](https://www.renesas.com/en/document/mas/sh-4-software-manual)
sections 2 and 7 distinguish architectural registers from memory operands.
For example, a pre-decrement save writes the base register and memory.
The memory write cannot name PR or an FR lane. Possible overlap between
symbolic memory addresses, cache lines and addressable MMU state remains
conservative. Device behavior and physical aliases require separate evidence.

**References and classification.** PC-relative literal loads and MOVA produce static references with the SH-4 alignment rules. Every 16-bit word is classified under one explicit FPSCR profile; the same word may legitimately classify differently under another profile, and no implicit default is permitted.

**Semantic gate.** The SH-4 manual opcode space is evaluated independently for every FPSCR profile. Semantic coverage separately proves FPU register grouping, banked-register effects, FPSCR writes, delay slots, and implicit system-register accesses.

## MC68000

**Profile boundary and state.** `Mc68000` excludes later-generation instructions and addressing extensions. A direct analysis point preserves the even 32-bit logical PC together with the MC68000's 24-bit bus-address projection; consumers must not treat different upper logical bytes as different physical code storage. Instruction extent is a variable number of big-endian words.

**Locations and flow.** Locations cover D0-D7, A0-A7, the user and supervisor stack storage selected by A7, status and condition fields, symbolic memory, and architecture-defined stack effects. The active A7 stack bank is explicit semantic context; an unknown bank produces conservative overlap. Register masks expand into physical register accesses. Effective-address pre-decrement and post-increment, LINK/UNLK, MOVEM ordering, exception frames, and read-modify-write memory forms are explicit. Flow covers branches, DBcc, JSR/JMP, dedicated subroutine and exception returns, explicit synchronous boundaries including CHK, ILLEGAL, TRAP, and conditional TRAPV, STOP as an interrupt-resumable wait, and indirect effective-address targets.

**References and classification.** Absolute and PC-relative effective addresses may produce static references or code targets according to the instruction's use. A first opcode word does not establish the extent or validity of every extension-dependent instruction. The existing first-word census is therefore a selector classification and must be named as such; it must not share the lossless full-encoding meaning of fixed-width `DecodedWord` APIs.

**Semantic gate.** The source-derived first-word space remains the encoding denominator, while semantic coverage uses the complete manual instruction and effective-address matrices. Logical-PC arithmetic, the 24-bit bus projection, and upper-byte aliases are checked explicitly. Zero-filled extension words are not semantic evidence.

MC68000 integer register storage is internal to the processor. A symbolic
memory operand cannot alias those registers or the SR, even with an unknown
address. Two memory operands still require a separate overlap check. A7
with an unresolved selector can affect either physical stack pointer.

**Destination-access review (2026-10-18).** The MC68000 entries in Motorola's
[Programmer's Reference Manual](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf)
(CLR pp. 4-73–74, MOVE from SR p. 4-125, Scc pp. 4-172–173) require a memory
destination read even though the old value does not contribute to the result.
Report both accesses as `Always`, at the operation width: CLR byte/word/long,
Scc byte, and MOVE from SR word. Data-register destinations remain write-only.
Absolute destinations also produce both read and write static references.

The review of memory-writing families used the instruction descriptions and
section 8, Tables 8-1–8-14, of the
[MC68000 User's Manual](https://www.nxp.com/docs/en/reference-manual/MC68000UM.pdf):

| Memory-writing forms | Destination operand access | Implementation review |
| --- | --- | --- |
| CLR, Scc, MOVE from SR | Read and write, including the discarded read | Missing reads corrected |
| ADD/SUB/AND/OR to memory, EOR; ADDI/SUBI/ANDI/ORI/EORI; ADDQ/SUBQ | Read and write | Already represented by `read_write_ea` |
| NEG/NEGX/NOT/NBCD/TAS; memory ASL/ASR/LSL/LSR/ROL/ROR/ROXL/ROXR | Read and write | Already represented by `read_write_ea` |
| BCHG/BCLR/BSET, immediate and register bit selectors | Read and write, byte memory operand | Already represented by `read_ea` and `write_ea` |
| Memory ABCD/SBCD/ADDX/SUBX | Read source and destination, write destination | Already represented by `register_pair_read_write` |
| MOVE; MOVEM/MOVEP registers to memory | Write destination; source reads remain separate | No destination pre-read added |
| BSR/JSR/LINK/PEA; exception-frame stores from CHK, divide, ILLEGAL, TRAP/TRAPV | Write stack destination; other source/vector reads remain separate | No destination pre-read added |

This corrects operand-access facts within the existing common protocol. The
access set does not specify ordering, bus-cycle counts, instruction prefetch,
or device behavior. A long operand remains one four-byte access description;
it does not claim one physical bus transfer. Other CPU profiles retain their
own source-derived access rules. These MC68000-specific reads must not be
inferred for another processor's clear, condition-set, or status-store forms.

**Codec placement review (2026-10-18).** The existing `TypedIsa` alignment
contract was checked across all 20 CPU crates. MC68000, SH-2, and V810 ignored
the location despite requiring halfword alignment; their single-instruction
codecs now reject odd locations. SH-4, both ARM processors' ARM/Thumb profiles,
PSX R3000A, VR4300, Gekko/750CL, Allegrex, and R5900 already check the required
alignment. The remaining profiles permit byte-aligned instructions. This
review and correction concern instruction alignment, not all overflow, bank,
segment, target, or sequence-placement rules. The common protocol is unchanged;
location-free byte/word codecs still provide encoding identity only.

## NEC V30

**Profile boundary and state.** `V30` models native mode. A direct code location is a segmented address, not a flattened integer. Prefix order belongs to exact encoding identity, while semantic prefixes modify the meaning of the wrapped instruction. Interrupt recognition after STI and SS loads is explicit successor context; every taken or repeated direct edge carries the post-instruction state rather than the input state.

**Locations and flow.** Locations cover byte and word registers, segment registers, individual flags, symbolic segmented memory, ports, and documented external registers. Register aliases share physical storage. REP-family prefixes produce conditional repeated accesses without simulating iteration counts; segment overrides alter memory-address selection; bus lock does not create a second semantic table. Flow covers conditional branches and loops, near and far direct or indirect jumps and calls, dedicated returns, software-interrupt traps including conditional INTO, HLT as a wait, and BRKEM as an instruction-set exit.

**References and classification.** Near references retain the current segment; far references carry both segment and offset. Immediate ports and statically addressed memory form static references. Prefix, escape, and ModR/M failures do not define a safe recovery length, so the profile remains strict-decode-only. Raw source bytes must not remain an executable `Instruction` variant.

IN and OUT with immediate addresses produce `Reference::Port { port, byte_len }`
with the transfer direction. Immediate locations compare their byte ranges in
the I/O address space. DX supplies a runtime address, so the access remains
symbolic and its relation to any immediate port is `Unknown`.
See the [NEC V20/V30 User's Manual, p. 4-3](https://www.dosdays.co.uk/media/nec/NEC-V20-V30-Users-Manual.pdf).

**Semantic gate.** The native primary, secondary, prefix, and ModR/M maps supply independent denominators. Every prefix-compatible form, implicit flag or stack access, string operation, and native-to-emulation exit is covered.

## NEC V30MZ

**Profile boundary and state.** `V30Mz` uses the V30 native semantic vocabulary only for forms proven to exist on V30MZ. The `0F` extension space and REPC/REPNC prefixes remain outside the profile. Code locations stay segmented, and the shared analysis-point shape retains the same interrupt-recognition successor context.

**Locations and flow.** Storage, flow, and reference shapes that are architecturally identical may reuse the first-party V-series types. Reuse does not import V30-only instructions or semantic entries. Every accepted wrapper instruction has the same effects as its source-proven V30MZ form.

**References and classification.** Near, far, memory, and port references follow the V30 design. Undefined primary bytes and invalid prefix sequences remain strict decode errors with no invented lossless extent.

**Semantic gate.** The V30MZ manual's independent primary-selector partition is the admission gate. Semantic coverage is derived for the exact subset rather than inferred from successful reuse of the V30 implementation.

## SM83

**Profile boundary and state.** `Sm83` covers all assigned base and CB-prefixed forms and rejects illegal selectors. A direct code location is a wrapping 16-bit address.

[Pan Docs, block 1](https://gbdev.io/pandocs/CPU_Instruction_Set.html) assigns
selector `0x76` to HALT. Of the 64 possible `Load8` field pairs only 63
encode a load. Both indirect operands give `EncodeError::IndirectLoadPair`
when requesting a form, bytes, or static semantics. A decoded HALT still
has its wait boundary.

**Locations and flow.** Locations use physical byte registers and individual flag bits; 16-bit pairs are views rather than duplicate storage. SP, interrupt-master state, symbolic memory, and the high-page I/O addressing forms are included. HL increment/decrement transfers and stack instructions report implicit updates. Flow covers conditional branches, jumps, calls, dedicated returns and RETI, restart-vector calls, HALT as a wait, and STOP as a profile-owned stop boundary without importing platform device behavior.

**References and classification.** Relative, absolute, and restart-vector control destinations belong to control flow. Absolute data and high-page immediate operands form static references where their address is fixed. Illegal base selectors occupy one byte, while the complete CB map and assigned instructions have selector-determined extents, so complete input supports exact classification.

**Semantic gate.** The independent base and CB selector maps are extended with access and flow facts for every assigned form, including flag-only operations, pair aliases, implicit SP changes, and interrupt-state changes.

## V810

**Profile boundary and state.** `V810` covers the seven architectural formats and documented bit-string and floating-point subopcodes. A direct code location is a halfword-aligned 32-bit address.

**Locations and flow.** Locations cover R0-R31, implemented system registers and PSW fields, symbolic memory, and the distinct I/O address space. Register zero does not report architectural writes. Bit-string operations include their implicit register set and memory accesses. Flow covers conditional branches, JR, link-producing JAL, register-indirect JMP, the TRAP synchronous boundary, RETI as an exception return, and HALT as a wait.

**References and classification.** PC-relative branch and jump displacements produce code targets; memory and I/O operands remain symbolic unless placement and immediate fields establish a target. The first halfword identifies an instruction format for assigned opcodes, but reserved selectors do not yet justify a universal rejected extent. Coverage classification therefore remains selector-level until the manual establishes exact recovery units.

**Semantic gate.** Every primary opcode, reserved field rule, bit-string subopcode, floating subopcode, system register, and format-specific implicit effect is independently enumerated.

## ARM7TDMI

**Profile boundary and state.** `Arm7TdmiArm` and `Arm7TdmiThumb` are separate little-endian profiles. Direct code locations carry both address and instruction-set state when they cross a profile boundary. ARM locations require four-byte alignment. Thumb locations require two-byte alignment, with a four-byte requirement for BX PC.

**Locations and flow.** Locations cover physical banked and unbanked R0-R14 storage, CPSR fields, the current SPSR where defined, symbolic memory, and register lists expanded into physical accesses. Current processor mode is explicit semantic context and is never guessed when selecting banked registers. Condition codes make non-PC accesses conditional. Any instruction that writes PC, including data processing, loads, block transfers, branches, BL, and BX, contributes control flow rather than an ordinary PC write. BX with a general register retains its runtime state-selection rule. BX PC transfers directly to ARM state at PC + 8 in ARM code or PC + 4 in Thumb code, with wrap and any ARM fallthrough preserved. ARMv4T LDR pc requires a word-aligned read, rejects a loaded low pair of 10 and keeps ARM state. Software interrupts are synchronous trap boundaries. Return-looking operand patterns remain jumps unless the architecture defines a dedicated return form.

**References and classification.** Branches produce code targets. PC-relative references use the architectural PC bias and identify the bytes in storage. A word transfer uses the aligned word. The effective address retains the low bits for rotation on a load. Placed validation rejects a known odd halfword address. See [ARM DDI 0100I](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf) A2.8, A4 (BX and LDR) and A7.1.19. ARM-state words have exact fixed-width classification. Thumb BL pairs and rejected halfword classes require selector classification unless their complete extent is source-proven.

**Semantic gate.** ARM and Thumb instruction tables have separate denominators. The gate covers predication, banked and status registers, register-list order, PC-as-operand rules, memory writeback, interworking, and every PC-writing form.

## ARM946E-S

**Profile boundary and state.** `Arm946EsArm` and `Arm946EsThumb` extend the ARMv4T profiles only with ARMv5TE forms admitted by the processor scope. They do not widen to ARMv5TEJ or ARMv6. Code locations and interworking targets follow the ARM7TDMI design.

**Locations and flow.** Source-identical ARMv4T forms may reuse location types and semantic helpers under the same explicit processor-mode context. ARMv5TE DSP status effects, enhanced multiply forms, doubleword transfers, CLZ, BKPT, BLX, and admitted coprocessor forms receive explicit entries. BLX carries its direct or indirect instruction-set-state transition, and BKPT is a synchronous trap boundary.

**References and classification.** ARM words use exact classification and Thumb uses selector classification under the same rules as ARM7TDMI. An encoding inherited from the base implementation remains rejected if it is outside the exact ARM946E-S profile.

**Semantic gate.** ARMv4T entries are revalidated against the ARM946E-S boundary, and the ARMv5TE extension denominator is independently source-derived. Shared code is not extension coverage.

## TLCS-900/H

**Profile boundary and state.** `Tlcs900H` covers the exact TLCS-900/H primary, register, source-memory, and destination-memory maps. A direct code location uses the architecture's 24-bit program address rather than an unconstrained host integer.

**Locations and flow.** Locations cover current-bank and general registers, status and control fields, stack state, symbolic memory, and architecture-defined register views without double-counting aliases. The current register bank is explicit semantic context; unknown bank state is represented conservatively rather than mapped to an arbitrary bank. Auto-increment, auto-decrement, stack, multiply/divide, and block operations expose implicit accesses. Flow covers relative and absolute branches, calls, dedicated returns, software-interrupt traps, and HALT as a wait.

**References and classification.** Fully determined code destinations become direct control targets. Immediate and PC-relative non-control addresses become static references. Map prefixes and variable operand extensions make recovery after a rejected sequence ambiguous, so the profile remains strict-decode-only even though each selector map has an independent census.

**Semantic gate.** Each manual map is an independent denominator. Semantic entries cover every size variant, current-register selection, memory extension, condition, implicit stack access, and dummy or reserved selector boundary.

## VR4300

**Profile boundary and state.** `Vr4300Fr0` and `Vr4300Fr1` cover the declared MIPS III CPU and the FPU combinations valid under the selected CP0 Status.FR state while excluding an opaque CP2 operation field. FR is decode-profile state because it changes FPU register validity and physical pairing. A direct code location is an aligned 64-bit virtual address. A general Status write makes the successor profile unavailable unless FR is independently established; ERET preserves the selected FR profile while restoring its architectural control state.

**Locations and flow.** Locations cover GPRs, HI, LO, LLbit, CP0 registers and fields, the physical FGR storage and FR-selected FPR views, FPU control, typed CP2 transfer registers, and symbolic memory. Register zero never reports a write. Loads, stores, atomic operations, TLB/system forms, floating operations, and coprocessor transfers include implicit locations. Flow covers normal and likely branches, coprocessor branches, jumps, link-producing transfers, synchronous traps including SYSCALL/BREAK, ERET as a dedicated exception return, and delay-slot execution or annulment. A jump through the conventional link register remains an indirect jump.

**References and classification.** Placed branches and jumps form code targets. Memory operands remain symbolic without register values. Every 32-bit word has an exact classification under the selected FR profile, and the rejected result cannot make an FR-invalid FPU form or excluded CP2 operation bits executable.

**Semantic gate.** CPU, COP0, and FPU tables remain independently sourced and are evaluated under both FR profiles. The semantic denominator includes FGR pairing, odd-register validity, branch-likely slots, 64-bit register effects, LL/SC state, FPU condition fields, and the explicit CP2 exclusion.

## Gekko and PowerPC 750CL

**Profile boundary and state.** `PowerPcGekko` and `PowerPc750Cl` share source-identical executable forms but have different special-purpose-register maps. A direct code location is an aligned 32-bit address. The selected processor profile owns SPR admission.

**Locations and flow.** Locations cover GPRs, FPRs, condition-register fields, XER fields, LR, CTR, FPSCR fields, time-base and admitted SPRs, GQRs, and symbolic memory. Update-address loads and stores, string/multiple transfers, record forms, overflow forms, paired-single operations, and locked-cache forms expose their implicit accesses. Flow covers conditional and unconditional relative or absolute branches, link-producing transfers, LR/CTR indirect targets, synchronous traps and system calls, and dedicated exception returns without delay slots. Return mnemonics that alias branch-to-LR forms remain indirect branches at the ISA layer.

**References and classification.** Direct branch displacements form code targets; absolute operands produce static references when the instruction form establishes an address. Every word is classified under the selected processor profile, so an SPR accepted by 750CL may remain outside Gekko.

**Semantic gate.** Shared instruction entries are checked against both primary manuals, and processor-specific SPR effects use separate denominators. Paired-single, quantized memory, condition-field, update-address, and link/CTR effects are explicit.

## Intel 80386

**Profile boundary and state.** `I386Code16` and `I386Code32` make the code-segment D-bit default explicit. A direct code location retains code-segment identity and offset; it is not flattened without a descriptor-derived base supplied by a higher layer. Operand- and address-size overrides remain instruction facts. The SS descriptor's address size selects physical stack-register and memory views. Interrupt recognition after STI and SS loads is explicit successor context, and every direct edge carries its post-instruction state.

Placed codecs, static semantics and checked assembly require each instruction or data extent to
fit in the selected 16-bit or 32-bit offset window without wrapping. The last
byte may occupy the maximum offset. A label past that byte is rejected.
Architectural successor arithmetic is independent of contiguous placement.
Descriptor limits remain outside the profile.

**Locations and flow.** Locations cover physical general-register storage and its byte/word/dword views, segment, control, debug, test, EFLAGS fields, symbolic segmented memory, ports, implicit stack locations, and opaque external numeric-coprocessor state. The 80386 ESC interface retains its command and operand encoding but does not claim the external 80387 value-transfer or stack model. Explicit memory operands retain their architectural `MemoryWidth` object class, while instruction-defined contiguous stack regions use a semantic `MemoryExtent::KnownBytes` rather than borrowing an unrelated operand class. Prefixes modify the wrapped instruction's accesses rather than forming unrelated semantics. Flow covers conditional transfers, loops, near and far direct or indirect jumps and calls, dedicated returns and IRET, explicit software-interrupt and checked-trap forms, HLT and WAIT boundaries, task or gate boundaries represented by admitted forms, and every instruction form that writes the instruction pointer. Code-16 sequential and short-relative offsets wrap at 16 bits; code-32 offsets retain 32-bit wrapping.

**References and classification.** Near references retain the current code segment; far pointers retain selector and offset. Immediate ports and absolute displacements form static references only when the address model establishes them. Prefix and ModR/M parsing is variable length, and invalid sequences have no universal recovery extent, so both profiles remain strict-decode-only.

IN and OUT report `Reference::Port { port, byte_len }` for immediate addresses,
including the effective operand size after overrides. These I/O ranges contain
one, two or four consecutive bytes. DX-based ports, including INS and OUTS,
remain symbolic and may overlap any immediate port. See the
[Intel 80386 Programmer's Reference Manual, §§8.1.1 and 8.2](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=145).

**Semantic gate.** Code-16 and code-32 use separate denominators over primary, secondary, prefix, and ModR/M maps. The semantic gate covers aliases, partial-register overlap, implicit stack and string registers, flag subsets, far control flow, external coprocessor command effects, and prefix legality. A separate 80387 profile would require its own source denominator before exposing x87 stack meaning.

## Allegrex

**Profile boundary and state.** `Allegrex` covers the declared PSP CPU, FPU, and VFPU manuals. A direct code location is an aligned 32-bit address. The current VFPU source, target, and destination prefixes are semantic context because they select source components and destination masks without changing instruction identity.

**Locations and flow.** Locations cover GPRs, HI, LO, admitted special and control registers, FPRs and FCRs, VFPU scalar/vector/matrix and control locations, prefix state, condition fields, accumulators, and symbolic memory. Register zero never reports a write. VFPU prefix consumption and implicit condition or control effects are explicit; known valid prefixes select component reads and masked destination writes, while unknown valid prefix state produces conservative conditional lane effects rather than a guessed value. Manual-prohibited or restriction-violating prefix combinations fail closed instead of assigning the unbounded hardware result a normal access set. Instructions for which prefixes have no effect preserve the pending prefix stacks. Flow covers MIPS branches including likely forms, VFPU branches, jumps, link-producing transfers, BREAK/SYSCALL trap boundaries, and delay-slot execution or annulment. A point after an unanalyzed delay slot carries unknown prefix context until sequence analysis composes the slot. A conventional jump through the link register is not a dedicated return instruction.

**References and classification.** Direct branches and jumps form code targets; memory operations remain symbolic ISA accesses unless a separate value-analysis layer refines them. Every word has an exact CPU/FPU/VFPU classification under the declared profile.

**Semantic gate.** CPU, FPU, and VFPU manual-form denominators remain separate and independent. The gate covers all 268 rows in the VFPU User's Manual prefix-validity table in addition to VFPU operand grouping, prefix-state reads and writes, condition codes, branch-likely slots, and implicit accumulator or control effects.

## R5900

**Profile boundary and state.** `R5900` covers the PS2 EE CPU, multimedia extensions, COP0, COP1, and VU0 macro-mode COP2 forms in the declared manuals. A direct code location is an aligned 32-bit EE address.

**Locations and flow.** Locations cover 128-bit GPR storage and its operand views, HI/LO banks, SA, CP0 and performance state, FPRs and floating control, VU0 vector floating and integer registers, ACC, scalar control values, vector status fields, and symbolic memory. Register zero does not report a write. Packed operations, vector lanes, accumulator effects, and memory-update forms expand to their architectural locations. Interlocked instruction forms use the same static storage facts as their non-interlocked counterparts; interlock timing is outside this protocol. Flow covers normal and likely branches, link-producing transfers, jumps, synchronous traps including SYSCALL/BREAK, ERET as a dedicated exception return, and delay-slot execution or annulment. A conventional jump through the link register remains an indirect jump.

**References and classification.** Direct branch and jump targets are code targets. CPU and VU memory operands remain symbolic ISA accesses; a separate value-analysis layer may refine them. Every word has an exact classification; reserved top-level, COP, and vector encodings remain non-executable rejected results.

**Semantic gate.** CPU, EE multimedia, COP0, FPU, and VU0 macro-mode manual chapters retain separate source-derived denominators. The semantic gate covers lane-level reads and writes, accumulator and scalar control effects, both HI/LO banks, conditional links, memory updates, and branch-likely slots.

## Entry-mode convergence

[Explicit entry modes](ISA.md#explicit-entry-modes) are an assembler capability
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

Any design amendment discovered during implementation invalidates this gate. The review restarts from the common protocol and re-evaluates every profile section, including profiles believed to be unaffected, before the implementation is accepted. The review may reject the amendment and require the implementation to conform to the prior design; adding a local paragraph or test is not a substitute.
