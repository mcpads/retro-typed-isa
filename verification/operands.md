# Variable lengths, spelling and storage

[Verification](README.md) · [Commands and fixed words](modes.md) · [Sources](identity.md#source-coverage) · [Branch math](variable.md)

When several byte strings name the same public operands, the expected
source span and preferred spelling are two separate inputs. An indexed
operand may retain its original SIB byte. A redundant segment prefix may
survive only in the decoded source. A test for just one of these properties
can miss a change to the other.

## Byte-oriented profiles

| Profile | Operand product |
| --- | --- |
| [SM83 and Z80](modes/byte.rs) | Vary literals and relative fields under the documented primary and prefix tables. Include signed IX/IY offsets, indexed CB selectors and displaced immediates. [Z80 ports and BIT](../crates/z80/tests/port_and_bit_fields.rs) have separate effect checks. |
| [RP2A03](modes/mos.rs) | Each physical opcode with every literal of its width. For undocumented selectors retained by opcode, compare the public mnemonic and mode with the independent table as well. |
| [HuC6280](modes/mos.rs) | Each non-block encoding with all literal bytes. Five block transfers use [symbolic source, destination and length](kani/variable/classic.rs) in `kani variable`. [T-state tests](modes/mos/hudson_state.rs) include the incoming clear, set and unknown cases. |
| [W65C816](sweep/wdc.rs) | All immediate, address and bank byte combinations in each of the four M/X profiles. [Length tests](modes/mos.rs) also present extra bytes to narrow modes. [Status changes](modes/mos/wdc_state.rs) cross both REP and SEP, all 256 masks, five entry modes and every variable-width immediate with a NOP suffix. |

The [typed products](modes/mos/fields.rs) cross mnemonic, addressing mode
and operand variant from the manual tables. These include illegal tuples
that no byte sequence can supply. The [6502 family notes](../reference/profiles/6502.md)
explain why an unspecified TMA source and PLB at an emulation stack
boundary can leave a semantic question open.

## MC68000

The [first-word generator](mc68000.rs) produces a named tuple for each
of 45,816 admitted words. The [long product](mc68000/extensions.rs) varies
each of 19,029 extension positions over all 65,536 values, keeping the
remaining words of that tuple fixed. This checks operand order and
rejection of unavailable brief-index fields. Separate [MOVEM and DBcc
products](modes/m68k.rs) exercise masks and signed displacements.
[Status and updates](modes/m68k_state.rs) use incoming privilege and
address registers. An initial extension and a final extension are not
varied jointly over 2³² pairs.

## TLCS-900/H

[Primary](tlcs_families/primary.rs), [register](tlcs_families/register.rs)
and [memory](tlcs_families/memory.rs) tests supply address bytes and a
second selector independently. Rejections have sufficient trailing bytes
to distinguish a reserved selector from a truncated instruction.
The memory tests include compact registers, displacements, indexed
register pairs, predecrement, postincrement and the LDAR-only form.

- [LD](tlcs_addresses.rs) crosses every direct 8-, 16- and 24-bit address
  with eight registers, three widths and both directions. Other memory
  operations use representative 24-bit addresses.
- [LDC](modes/tlcs.rs) crosses width, direction and control code with
  compact and extended registers. The [control map](../reference/profiles/tlcs900h.md)
  has holes between DMAM and the next channel. See the [Lean model](identity.md#field-models).
- [Stack tests](modes/stack/tlcs.rs) compare memory relative to a common
  incoming XSP. A second automatic update of XSP can leave the address
  relation unknown. [Direct boundaries](../crates/tlcs900h/tests/direct_boundaries.rs)
  distinguish the 24-bit bus from a 32-bit register.

## V30, V30MZ and 80386

The [NEC tables](nec_map.rs) distinguish the primary and 0F maps of the
two CPUs. [ADD](nec_address.rs) covers the ModR/M, displacement and
segment combinations in both directions. A register-to-register alias
or a longer displacement must consume the original bytes and give the
specified preferred encoding. [String operations](nec_prefix.rs) cover
14 opcodes, all strings of zero through three prefixes from nine choices
and, on MZ, four through seven from seven choices. The eighth-prefix
rejection uses CMPSW. Long products do not repeat all short effect checks.

For [80386](intel.rs), vary Code16/Code32, operand and address overrides,
segment selection and group prefixes. The [address product](intel/address.rs)
includes every SIB value. The ModR/M product fixes prefix order.
[Non-ModR/M](intel/implicit.rs) and [ADD](modes/intel.rs) products test
prefix permutations separately. The [typed address tests](../crates/i386/tests/address_legality.rs)
check displacements, missing SIB bytes and the 15-byte boundary.
An arbitrary sequence of 15 bytes is outside these products.

## Storage comparisons

The [stack](modes/stack.rs), [byte](modes/stack/byte.rs) and
[banked stack](modes/stack/mos.rs) tests use an incoming stack pointer
shared by both operands. [Interrupt recognition](modes/interrupts.rs)
distinguishes flag state from an inhibition lasting through the next
instruction. See [effects](effects.md) for the corresponding models and
the limits of comparisons between different program points.
