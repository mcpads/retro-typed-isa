# Memory permissions and image protection

[Static semantics](../../SEMANTICS.md) · [Memory guide](../../guides/memory.md#check-memory-permissions) · [Register values](registers.md#register-analysis) · [Alignment](bounds.md#data-alignment-at-a-known-instruction)

## Resolved memory operands

For Z80 and W65C816 repeat instructions and HuC6280 block transfers see
[whole-instruction checks](repeats.md). Supply the first iteration
directly or use `with_repeats` on Z80 and W65C816 to derive it from
an independent graph entry. For V30 and V30MZ see
[segmented strings](segmented-strings.md). For a HuC6280 transfer after
TAM see [mapped blocks](banked-memory.md#blocks-after-tam).

At the consumer layer, refine the existing memory accesses at a
reachable graph index using the exact instruction form, analysis point
and incoming register facts. Keep each original access, including its
direction, condition and multiplicity. Report each contiguous part as
a [byte span](registers.md#values-and-byte-ranges-on-checked-paths) in one declared
CPU byte space. A supported wrap splits a span. Other boundary crossings fail. A missing input, unsupported rule
or failed alignment check stays visible as an error for that operand.
A pointer fetch proves no contents for the indirect operand.
See [usage and example](../../guides/memory.md#check-memory-permissions).

The layout policy checks each part against one declared readable or
writable interval. Any overlap with a write-protected interval forbids
the write. Check conditional effects as possible accesses. Include every
reachable instruction in the supplied graph and reject unresolved effects.
The caller establishes entry facts, mappings, aliases, permissions,
interrupt assumptions and the coverage of opaque exits. Multiple byte
effects remain separate, including the two SM83 stores of SP. To prove
that a sequence addresses one specific object, check its parts against
that declaration separately. No policy here
selects a mapper, device model or runtime memory contents.

Each [enabled profile](../../guides/setup.md#choose-a-profile-type) has
its own address and update rules. See [segments and pages](banked-memory.md)
and [other address models](../../guides/operand-profiles.md) before
supplying entry values. Existing explicit alignment and bounds consumers
can supply checked spans in the same space.
No width-based default applies to unresolved, banked,
segmented, aggregate or I/O locations. The protocol, encoded forms and
source denominators are unchanged. The [inventory tests](../../crates/program-analysis/tests/memory_inventory.rs)
check that refining a location preserves the underlying effects.

* SM83 uses the same pair and high-page inputs as `memory_accesses`.
  [Stack operations](https://rgbds.gbdev.io/assets/files/gbz80.7-f996438beda0455286987ce61fc8490d.pdf#page=14)
  decrement before a write and increment after a read. SP wraps in 16 bits.
* Z80 [loads, exchanges and stack operations](https://www.zilog.com/docs/z80/um0080.pdf)
  use 16-bit memory addresses. Sign-extend the displacement from IX or IY.
  Split a word starting at `$FFFF` into two spans. PUSH, CALL and RST write
  at SP minus two. POP, returns and exchanges use the old SP. Conditional
  calls and returns retain their occurrence. A non-repeating block operation
  exposes one step. Port cycles remain unsupported. For LDIR, LDDR,
  CPIR and CPDR use `with_repeats` to check the entire operation.
* MC68000 [effective addresses and transfers](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=232)
  use logical addresses. Reject each transfer whose extent crosses a
  24-bit bus boundary. Bytes can be odd, words and longwords must be even.
  A7 steps by two on byte transfers. The second operand sees earlier
  address updates, even when two reads share a storage fact. A single
  read-modify-write destination updates its register once. [MOVEM](movem.md) uses
  the selected register count, including for predecrement. Its PC base
  follows the mask. MOVEP exposes two or four separate byte lanes.
  Empty masks, exception frames and unknown stack banks cannot certify
  a memory policy. The caller handles aliases of the logical addresses.
* RP2A03 [indexed operands](https://www.masswerk.at/6502/6502_instruction_set.html)
  distinguish zero-page and 16-bit addition. S names the next page-one
  store. Pushes decrement S after each byte and pulls increment it first.
  `MemoryAddress::pointer_bytes` preserves NMOS page wrap for both zero
  page and indirect JMP. AHX, SHX, SHY and TAS stores remain unsupported.
* W65C816 uses DBR for absolute data and PBR for indexed indirect control.
  Absolute indexing and word transfers can carry into a different
  data bank. Indexed control pointers stay in the program bank. D and
  stack-relative offsets address bank zero. The [WDC rules, §§7.1–7.3](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=50)
  distinguish direct-page wrap in emulation with DL zero, including
  the exceptions for PEI and long pointers. PEA and other listed transfers
  can cross the stack page before S settles in page one. See the
  [boundary examples](https://wiki.superfamicom.org/instruction-wrapping).
  The [SNES CPU test notes](https://github.com/gilyon/snes-tests/tree/main/cputest)
  identify undocumented behavior for PLB at S = $01FF and (d,X) with
  nonzero DL in emulation. Keep a disputed page or bank crossing
  unsupported. Non-indexed indirect control pointers at an unresolved
  bank edge stay symbolic. A single iteration cannot certify an entire
  MVN or MVP transfer. Use `with_repeats` for both operands and the continuation.
* PSX resolves the signed displacement with the visible base GPR,
  including a delayed base. This establishes addressed bytes only.
  Use the [readiness check](registers.md#register-analysis) separately.

* Allegrex uses the incoming base and a signed displacement in a 32-bit
  virtual address space. Use natural alignment for ordinary integer, FPU
  and VFPU accesses, including 16 bytes for LV.Q and SV.Q. A
  [merge](../profiles/mips.md#partial-loads-and-stores) selects integer
  bytes or VFPU words within an aligned block. SC keeps its conditional
  write. A store in a likely slot remains subject to the policy whenever
  that slot can execute. CACHE effects have no ordinary data extent and
  cannot certify permissions. This covers the forms admitted by the
  [Allegrex profile](../profiles/mips.md#allegrex).

### Finite addresses

`memory_operands` uses single constants. When an address is unresolved,
`memory_cases` can run the same profile rules with
[finite inputs](registers.md#finite-alternatives). Each alternative is
one complete operand list, including every split part, direction and
conditional effect. A profile without the optional `operands_with`
rule keeps its single list. Missing or excessive inputs never justify
dropping an access.

`verify_memory` and the image checks require permission for every
operand in every alternative. A previously unresolved operand can now
pass or identify a particular denied byte. `MemoryCases::strided`
recognizes multiple evenly spaced starts of a single aligned or
profile-resolved access with constant width. Its indices enumerate the
distinct starts in increasing address order. Padding between selected
fields needs no permission. Irregular sets, wraparound parts and
unaligned errors still receive individual checks.

### Image protection

The optional [image check](../../guides/memory.md#protect-code-and-literals) validates
the encoding of every supplied instruction and protects every byte,
including unreachable inputs. Instruction spans must be disjoint.
Reject wrapping encodings, including a W65C816 PC crossing its program
bank. Use the same logical address space for code, literals and data.
Protect all supplied literal words whether or not they were read.

Check all reachable writes, including conditional effects and every
contiguous part of a split access. Each additional protected region
may admit explicitly declared data exceptions wholly inside that region
and disjoint from code and literals. All ordinary policy checks and
other regions remain in force. The result covers this entry and graph.
Use the [installed byte check](image.md#installed-bytes) to compare
instructions and words to the output. The caller establishes that those
bytes are present at entry. Use the [storage check](image.md#storage-aliases)
for declared aliases. The caller owns mapping validity, external writers,
opaque exits, interrupts and device behavior.

### SuperH address updates

Use the [SH-2](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual)
and [SH-4](https://www.renesas.com/en/document/mas/sh-4-software-manual)
transfer rules at the placed point. Resolve pre-decrement at the reduced
address and post-increment at the incoming address. Propagate the update
by the selected transfer width, including eight bytes for an SH-4 FMOV
pair with PR=0 and SZ=1. The [SH-4 manual](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=165)
leaves quadword transfer in double precision undefined. The reserved
PR=SZ=1 profile rejects F-group instructions. See the
[FMOV selector tests](../../crates/program-analysis/tests/sh4_memory.rs).
A MOV that loads its own address register loses the old pointer.
MAC reads through Rn before Rm. With a shared register, both operands
have distinct symbolic sources. The first uses `PostIncrement` and the
second uses `Displacement` from the entry register by two or four bytes.
The register advances twice. Each read has its own address check.
See the [register combinations](../../crates/program-analysis/tests/superh_memory.rs).

An entry may bind GBR explicitly. On SH-2 it may also bind VBR. LDC and
STC transfer the register value used to locate a [TRAPA vector](../profiles/superh.md#sh-2).
An unknown VBR leaves that read unresolved. R0 indexing uses the bank at the site.
Preserve both sides of read-modify-write instructions. Report unknown
banks, exception frames and cache effects as unresolved or unsupported.
The graph retains its existing [slot rules](../../crates/program-analysis/tests/superh_slots.rs).
On SH-4, [TAS.B and MOVCA.L](../profiles/superh.md#sh-4) each add a
conditional block write. A scalar grant cannot cover that write.
The standalone alignment checks still require every operand to resolve.

### ARM7TDMI access when executed

Use the original ARM or Thumb instruction and the physical registers at
its analysis point. A conditional memory effect means the access takes
place if the condition holds. No predicate is assumed true for the
successor. Preserve both effects of SWP and a separate error for every
unresolved operand. The permission check considers every possible write.
The caller owns the address map, device restrictions and IRQ conventions.

Keep the effective address separate from the storage bytes. For a
normally completing pre-v6 scalar word transfer use the aligned word.
Record the right rotation on loads. A strict field check additionally
requires natural alignment at the effective address. A load into PC
must itself be aligned. Reject odd halfwords, misaligned multi-register
transfers and arithmetic overflow in the address or span. The existing
`verify_arm_offset` contract still requires an unconditional scalar
offset without write-back.

Use the incoming base for post-indexing and the adjusted base for
pre-indexing. Check block and stack ranges from the first addressed
word through the last, independent of the final base. For each register's
physical bank and bytes, inspect the [register-list words](arm-words.md).
An aggregate span alone cannot certify write-back, a loaded value or
an indirect destination.
For subsequent instructions, propagate known unconditional scalar
and block base updates. A conditional base update loses the constant.
Keep a Thumb multiple-load base unknown when the list also loads it.
An unknown bank, missing carry input for RRX or coprocessor-defined
width cannot authorize an access.
The same rules apply to inherited ARM946E-S forms. The
[ARM946E-S profile](../profiles/arm.md#arm946e-s) also resolves
LDRD and STRD as a single eight-byte operand. Require alignment at the
effective address, with no rounding or rotation. A post-index transfer
still uses the incoming base when its update is unknown. PLD is an
address hint and supplies no data access. No fault handler, alignment
control or device settings are inferred.

See [ARM DDI 0100I](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf),
sections A2.8, A4.1.26, A4.1.102, A5 and A7.

### Predicates on ARM-state memory instructions

`RegisterAnalysis::arm_predicates` is available for `Arm7TdmiArm` and
`Arm946EsArm`. Each graph starts with all 16 assignments to NZCV. At
each instruction, assignments passing `ArmInstruction::condition()`
contribute the possible new flags. Failing assignments keep their old
flags. The analysis joins whole assignments, including backedges, so
N and V can vary while N ≠ V holds on every arrival. The unconditional
ARMv5 extension space passes for every assignment.

The analysis uses constants for the incoming physical registers. It
models CMP, CMN, TST, TEQ and the flag-setting forms of SUB, RSB, ADD,
ADC, SBC, RSC, AND, EOR, ORR, MOV, BIC and MVN with an ordinary destination.
Logical operations preserve V. With known operands they preserve C for an
unrotated immediate or a zero shift and take the outgoing bit for other
shifts. RRX and carry-dependent arithmetic use the same incoming C in
each assignment. For example, a conditional ADC of zero and zero with
S and CS leaves C clear on both paths. A following STRCS can be skipped.
The [carry model](../../verification/arm-carry.md) concerns the flags
only. An unresolved operand or another unsupported producer discards
the flags it may write. The profile determines aliases and writes,
including CPSR versus SPSR.

`ArmPredicates::verify_memory` retains the same access and alternative
checks for every instruction whose condition can pass. The separate
`RegisterAnalysis::verify_memory` and image checks keep every access.
Both outgoing edges receive the same flag possibilities. A false guard
does not refine registers, write-back, successors or later addresses.
Analyze each opaque resume separately and establish its entry values.
See the [ARM guard proofs and tests](../../verification/arm-guard.md).
For conditional write-back and later addresses use [guarded propagation](guarded.md).
