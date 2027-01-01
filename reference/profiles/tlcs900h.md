# TLCS-900/H

[Profile matrix](../../PROFILE_SEMANTICS.md#profile-matrix) · [Rust types](../../guides/setup.md#choose-a-profile-type) · [Static semantics](../../SEMANTICS.md)

Crate source for [`tlcs900h`](../../crates/tlcs900h/src/lib.rs)

**Profile boundary and state.** `Tlcs900H` covers the exact TLCS-900/H primary,
register, source-memory, and destination-memory maps. A direct code location uses
the architecture's 24-bit program address rather than an unconstrained host integer.

**Locations and flow.** Locations cover current-bank and general registers, status
and control fields, stack state, symbolic memory, and architecture-defined register
views without double-counting aliases. The current register bank is explicit
semantic context; unknown bank state is represented conservatively rather than
mapped to an arbitrary bank. Auto-increment, auto-decrement, stack, multiply/divide,
and block operations expose implicit accesses. Flow covers relative and absolute
branches, calls, dedicated returns, software-interrupt traps, and HALT as a wait.

**References and classification.** Fully determined code destinations become direct
control targets. Immediate and PC-relative non-control addresses become static
references. Map prefixes and variable operand extensions make recovery after a
rejected sequence ambiguous, so the profile remains strict-decode-only even though
each selector map has an independent census.

**Semantic gate.** Each manual map is an independent denominator. Semantic entries
cover every size variant, current-register selection, memory extension, condition,
implicit stack access, and dummy or reserved selector boundary.

## LDC control registers

For both directions of `LDC`, the operand must fit inside one named
register at its natural alignment. The [control register diagram, §3.2.5](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00115.pdf?did=7755&prodName=TMP95C061BDFG#page=9)
crosses out the fourth byte of each DMA counter/mode row. The
[selector map, p. 46](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=7)
places the word counter at `20H + 4n` and the byte mode register at
`22H + 4n`, for channels 0 through 3. The
[TMP95C061B register widths, p. 19](https://media.digikey.com/pdf/Data%20Sheets/Toshiba%20PDFs/TLCS-900%2CH%20Series.pdf#page=26)
confirm these widths.

For example, `C8 2E 22` writes DMAM0. A byte at `23H` or a word at
`22H` touches unmapped storage. Both the decoder and typed encoder
reject these forms. [The field checks](../../verification/modes/tlcs.rs)
also cover the reverse direction and extended register selectors.

The selector is a byte offset. `Location::ControlRegister`,
`ControlRegisterWord` and `ControlRegisterLong` retain the width of an
LDC access. For example, byte 1 overlaps word 0 and is disjoint from
word 2. Word 0 and longword 0 also overlap.

## Bit selectors

The [register form](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG#page=8)
encodes four bits even for a byte. The raw codec preserves all 16 values.
For a byte and an immediate selector of 8 through 15, the following
rules apply to static semantics and checked assembly.

* [STCF, p. 145](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=31)
  leaves the byte unchanged. An index supplied by A can select either
  half of the range. The selector is always consumed. C and the old
  destination byte feed the merge only in range, as does its write.
  A also remains an input when it is itself the destination. An
  immediate memory selector is three bits and always fits. These
  are data dependencies, with no claim about bus cycles.
* [ANDCF, p. 53](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=14),
  ORCF, XORCF and LDCF specify an undefined result. The profile returns
  `SemanticError::UnsupportedByteBit`.
* [BIT, p. 54](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=15),
  RES, SET, CHG and TSET give no rule for selecting a bit beyond the
  operand. The profile conservatively returns the same error. This
  leaves hardware behavior open.

## Status fields

The six active flags S, Z, H, P/V, N and C overlap F and SR. They are
disjoint from each other and from `Location::AlternateFlags` (F′).
[EX F,F′](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=40)
reads and writes both bytes. A partial flag update names only the
individual changed or undefined bits. A condition reads the fields in
its predicate. For example, signed less-or-equal reads S, P/V and Z.
See the [bit-level cases](../../verification/implicit.md).

[RCF, CPU900H-125](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=11)
has inconsistent prose and artwork. The flag diagram and
[Appendix B, CPU900H-163](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG#page=8)
agree on clearing H, N and C and preserving P/V. The profile follows
those two tables. No silicon observation is assumed.

## Register banks and aliases

The [900/H register file](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00115.pdf?did=7755&prodName=TMP95C061BDFG#page=5)
has four banks of XWA, XBC, XDE and XHL. XIX, XIY, XIZ and XSP are
independent of the bank. The [compact selectors](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=3)
and [extended map](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=6)
identify byte ranges in the same registers. For example, A is the low
byte of WA and XWA. SP is the low word of XSP. Implicit stack and
accumulator accesses use those same registers. Given RFP, the semantic
locations resolve `D0..DF` to the previous bank and `E0..EF` to the
current bank. Implicit A uses the bound byte register at compact index
1. This includes pointer, index and auto-update accesses. Instruction
operands retain the original codes. An unbound current or
previous bank can alias an absolute bank. Where the result depends on
the bank number, the storage relation is `Unknown`.

The [register file pointer](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00115.pdf?did=7755&prodName=TMP95C061BDFG#page=7)
and the interrupt mask occupy separate fields in the upper byte of SR.
Only two RFP bits vary on the 900/H.
[LDF](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=14)
accepts a bank number from zero through three.
[INCF and DECF](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00115.pdf?did=7755&prodName=TMP95C061BDFG#page=10)
read and write RFP, rotating through the four banks. These instructions
carry the resulting bank into the next analysis point. Restoring SR
from memory leaves the new bank unknown. Restoring F alone preserves it.

## Register roles and block instructions

In the [two-register arithmetic and logic tables, pp. 160–162](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG#page=5),
the prefix selects `r` and the operation byte selects `R`. Thus `CA 81`
reads A and B and writes A. CP only compares the inputs. For
[MUL and MULS, pp. 108–112](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=27), the low half
of the selected pair is a factor. [DIV and DIVS, pp. 73–76](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=34)
read the full pair and store the quotient and remainder in it. Both
families write twice the source width. The register form's `source`
field carries the pair selector.

[Block operations, p. 159](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG#page=4) expose BC and the actual
pointer registers. Copies use XHL and XDE or XIY and XIX. Comparisons
read A or WA and step just the selected source. Memory effects describe
one element. The input value of BC determines a repeat's extent.

## Direct data addresses

The [16 MiB data space](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00115.pdf?did=7755&prodName=TMP95C061BDFG#page=4)
uses [A0 through A23](https://media.digikey.com/pdf/Data%20Sheets/Toshiba%20PDFs/TLCS-900%2CH%20Series.pdf#page=12).
For example, a longword starting at `$fffffd` covers three bytes there
and one at zero. It has one memory location and two contiguous static
references. Absolute operands encoded with one or two address bytes
can still carry past `$ff` or `$ffff`. Device mapping and side effects
remain external.

## Stack and register operands

`MemoryLocation::stack_offset` compares locations at one incoming XSP.
`EffectiveAddress::Stack` begins at XSP. `StackPush` begins one transfer
width below it. [XSP operands](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=4)
with compact selector 7 or extended code FC also retain their signed
displacements and encoded one-, two- or four-byte adjustments.
For PUSH, POP and CALL with another automatic XSP update, the profile
keeps the individual memory facts as `StackWithUpdate` and leaves their
relative order and address overlap unresolved.

[SWI, p. 148](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=34)
saves SR and the next PC in a six-byte frame. It reads the four-byte
entry selected by the instruction. `EffectiveAddress::SoftwareInterruptVector`
retains the index because the vector base depends on the product.
[TMP95C061B §3.3.1](https://media.digikey.com/pdf/Data%20Sheets/Toshiba%20PDFs/TLCS-900%2CH%20Series.pdf#page=21)
specifies that SWI skips the interrupt-controller and mask-update steps
and increments INTNEST. [RETI, p. 129](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=15)
restores the frame and decrements INTNEST. Both instructions access
the word at control selector `3CH`.

The page numbers below refer to Toshiba's TLCS-900/H CPU manual. Widths
describe the transferred data, independent of the encoded instruction length.

| Instruction | Memory effect | Other effects |
| --- | --- | --- |
| [PUSH and POP](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=5), pp. 119–123 | Push writes and pop reads one byte for A or F, two for SR. | Update XSP by the transfer width. |
| [CALR](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=19), p. 58 | Push a four-byte return address. | The return site is the instruction start plus three. The target adds signed d16 to that site. |
| [LINK](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=19), p. 100 | Push the old long register before allocating locals. | The register receives the saved longword's address. The signed allocation changes XSP without another transfer. |
| [UNLK](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=37), p. 151 | Read four bytes at the incoming frame register. | Assign XSP from the frame register before popping into that register. The old XSP does not supply the address. |
| [MULA](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=29), p. 110 | Read one word through XDE and one through XHL. The addresses are independent. | Read and write the selected long destination, decrement XHL by two and update flags. |

For [CALL](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=18) and [RET](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=13), the same
[condition](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=5) guards the transfer, the four-byte stack
access and the XSP update. Code 0 only falls through. Code 8 always takes
the transfer. The other fourteen codes test flags and can do either.
An indirect CALL or [JP](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=4)
with a plain register target uses the register on the taken path.
The fixed first byte `B0` of `RET cc` encodes no address register.

### Branches with automatic address updates

[Pre-decrement and post-increment](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00115.pdf?did=7755&prodName=TMP95C061BDFG#page=17)
change an address register. The [step field](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=4)
selects one, two or four bytes. The [JP and CALL table](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG#page=11)
conditions the control transfer and return-address push. It leaves open
whether a missed transfer still performs the address update.

| Operand and condition | Static result |
| --- | --- |
| `F4` or `F5` addressing on JP or CALL, cc = 8 | Always transfer and update the pointer. CALL pushes four bytes. |
| Same addressing, cc = 0 or a flag test | `SemanticError::UnresolvedBranchUpdate { condition }`, including `F5 F1 D0` and `F4 F1 E0`. |
| Plain indirect JP or CALL, RET, automatic updates on data operands | Existing operand and condition rules apply. |

`decode_bytes` and `encode_bytes` preserve the valid encodings in both
addressing modes. `decode_with_semantics` wraps the error in
`SourceSemanticsError::Semantics` and checked assembly returns
`AssemblerError::Semantics`. The analysis point carries no flag assignment
that could rule out a missed transfer. Reporting a conditional access
would assert an instruction-defined guard that the manual has not established.
See the [downstream example](../analysis/tlcs900h.md#conditional-paths)
and [proof scope](../../verification/branch-conditions.md#tlcs-900h).

## Address operands

The [direct address fields](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG#page=1) denote unsigned
addresses. In particular, an eight-bit field spans `00h..FFh` regardless of
placement. Equal byte ranges name the same storage across encoding widths.
An [LDA](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=8) produces an address, a JP or CALL
uses a control target, and a direct memory transfer reports its actual
read or write range. A read-modify-write reports both directions.

[JP and CALL with a 16-bit immediate](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG#page=11)
assign that absolute value to PC. The [two-byte address range](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00115.pdf?did=7755&prodName=TMP95C061BDFG#page=21)
is `000000H..00FFFFH` even at a higher origin. Both forms supply a
direct control target, so checked assembly rejects an in-program target
in data or in the middle of an instruction. CALL saves the next PC.

For an indexed address the base register is 32 bits. The `03` extension
adds a signed byte register and `07` adds a signed word register.
The index width is independent of the destination width.

### Relative address loads

The [general addressing table](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=4) excludes extension
`13`. [LDAR](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=9) has its own five-byte format
`F3 13 lo hi op`. The last byte selects a word register at `20..27`
or a long register at `30..37` (hexadecimal). No other selector uses
this extension. These constraints apply to source bytes and typed operands.

LDAR produces an address reference without reading the referenced memory.
Add the signed little-endian displacement to the instruction start plus
four in the 24-bit address space. Fallthrough advances by five. In the
manual's example, `F3 13 41 13 34` at `1000h` refers to `2345h` and
falls through to `1005h`.
