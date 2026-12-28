# Independent fields in the same instruction

[Verification commands](README.md) · [Variable length encodings](variable.md)

The inputs are fields of the manual's bit layout. Construct bytes and
typed operands separately. Decoding must return those operands and consume
exactly those bytes. Encoding starts from the independently specified
instruction. No equality depends on first round-tripping through a codec.

## TLCS-900/H

Run `verification/check.sh kani direct`. [Toshiba CPU900H-43](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=4)
and [maps 169–171](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG#page=14)
specify [22 combinations](kani/direct.rs) of a 24-bit direct address and
a trailing field. Each combination checks both directions with independent
values for the two fields.

| First byte | Selector | Trailing field |
| --- | --- | --- |
| C2, D2 | 19 | Direct 16-bit destination |
| F2 | 14, 16 | Direct 16-bit source |
| F2 | 00, 02 | Byte or word immediate |
| C2, D2 | 38–3F | Byte or word immediate for each of eight operations |

## MC68000 and 80386

Run `verification/check.sh kani extensions`. The groups test fixed forms.
They leave both operand values free within those forms.

- [MOVE](kani/extensions/moves.rs) follows the [Motorola PRM](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf),
  §2.4 and pp. 4-116–118. The two long fields are an absolute address
  or immediate followed by an absolute destination. MOVE.W uses a signed
  PC displacement followed by a signed address-register displacement.
  One encoder harness selects any destination register. Eight decoder
  harnesses fix the register separately, including the reversed mode
  and register field order in the destination. This gives 13 harnesses.
- [ADD r/m32,imm32](kani/extensions/sib.rs) follows the
  [80386 PRM](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf),
  chapters 16–17. Both code modes use LOCK, FS and EBP + 4×ESI + disp32.
  The 16-bit default also needs address and operand overrides, reaching
  exactly 15 bytes. The 32-bit default uses 13 bytes. Both decoders
  take independent 32-bit displacements and immediates.
- The four [80386 construction and emission checks](../crates/i386/src/codec/operand_boundary.rs)
  split the encoder proof at the private instruction representation.
  Construction checks every field including the selected encoding.
  Emission starts with a separately specified structure and fresh
  symbolic values. The split depends on agreement at this boundary.
  It does not exercise the entire encoder in one solver invocation.

The two groups can take considerably longer than the finite case comparisons.
They retain unwinding assertions and use the bundled default solver.
