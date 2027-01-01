# x86 status inputs and conditional writes

The [instruction paths](implicit.md) include 183 rows for V30, V30MZ
and 80386. [NEC paths](lean/EffectInputs/Implicit/VSeries.lean) start
from PSW state, repeat count and shift count. [Intel paths](lean/EffectInputs/Implicit/Intel.lean)
vary privilege, gate type and selector values. The receivers expand a
whole FLAGS location to its fields before comparing direction and
occurrence. A change from one spelling to the other has no effect on the
comparison when it denotes the same bits.

## Zero shift count

The [V30 capture guide](https://github.com/SingleStepTests/v30/blob/2ba1d259fa3fc9a334f2825595454d7fc70e539a/README.md#L171-L196)
distinguishes an eight-bit count from the five low bits used by
[V30MZ](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=17). This matters when CL is unknown. The V30
fetches the operand even at zero. Only the nonzero path writes the
destination or arithmetic flags, and only that path consumes CY in ROLC
and RORC. An immediate 32 executes on the V30. On the MZ it takes the
zero path. See [MZ flag inputs](../reference/profiles/x86.md#nec-v30mz)
and the [arithmetic checks](effects.md#wonderswan-shift-and-rotate-inputs).

The following is a separate check of published [V30 core captures](https://github.com/SingleStepTests/v30/tree/2ba1d259fa3fc9a334f2825595454d7fc70e539a/v1/full/core)
at `2ba1d259`, using [MOO 1.2](https://github.com/dbalsom/moo/blob/main/doc/moo_format_v1.md).
Use the final immediate byte or the low byte of initial CX. Count tests
with a memory bus cycle at T1 (status 5 for read, 6 for write), once per
direction even on an odd word address. Restore omitted final registers
from the initial snapshot. Compare FLAGS with mask `08D5h` for the six
arithmetic bits. Each archive contains 5,000 tests.

| Archive stem | Count 0 | Memory read at 0 | Memory write at 0 | Changed flags at 0 | Memory write at 32 |
| --- | ---: | ---: | ---: | ---: | ---: |
| C0.4 | 301 | 224 | 0 | 0 | 66 |
| C1.2 | 301 | 224 | 0 | 0 | 66 |
| D2.4 | 305 | 226 | 0 | 0 | 68 |
| D3.2 | 306 | 227 | 0 | 0 | 68 |

An unchanged value alone cannot distinguish preservation from assigning
the same value. The bus observation distinguishes the two memory paths.
The archives are optional evidence and are never fetched by the build.

## PSW and divide error

- On V30, [BRKEM enables MD restoration](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=199).
  [POP PSW](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=131) and [RETI](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=145)
  consult that latch. They write MD only when enabled. A native return
  from a call within emulation is one such context. In archive 9D, 2,492
  complete inputs have saved MD clear and 2,496 have it set. All end
  with MD set. Twelve cases lacked a complete word at the computed
  stack address. This sample covers the disabled path only.
- [V30MZ §3.1.5(j)](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=31) gives MD no emulation function.
  Treat it as absent on PSW saves and restores. [Interrupt entry](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=59)
  explicitly sets MD. No 8080 execution or hidden write-enable input follows.
- [DIV and IDIV on V30](https://github.com/SingleStepTests/v30/blob/2ba1d259fa3fc9a334f2825595454d7fc70e539a/docs/undefined_flags.md#L334-L385)
  replace the arithmetic bits before saving PSW on error. For archive
  F6.6, 2,436 of 2,463 exception records have different saved arithmetic
  bits from entry. For F7.7 the count is 3,050 of 3,103. Compare the saved
  word at the exception record's FLAGS address with incoming PSW. BRK,
  IE and DIR agree throughout. The instruction consumes those control
  inputs on the error path. An explicit interrupt to vector zero saves
  the incoming arithmetic flags as well.
- For MZ, see the [WonderSwan divide tests](https://github.com/FluBBaOfWard/WSCpuTest/blob/33e0d3b50b244659c423d64858ea7cf15a089d93/WSCpuTest.asm#L5171-L5840),
  [AAM test](https://github.com/FluBBaOfWard/WSCpuTest/blob/33e0d3b50b244659c423d64858ea7cf15a089d93/WSCpuTest.asm#L6080) and
  [return through IRET](https://github.com/FluBBaOfWard/WSCpuTest/blob/33e0d3b50b244659c423d64858ea7cf15a089d93/WSCpuTest.asm#L9591).
  The access model treats undefined outputs as clobbers. It does not
  predict their numerical values or hidden execution-unit state.

The [repeat rules](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=139) test the result of the first
comparison. At count zero, only the count input is needed. Incoming CY or
ZF does not control the first CMPS or SCAS. The cases include the two
V30 carry prefixes, both MZ repeat prefixes and both 80386 defaults.

## 80386

The code and stack profiles leave CPL, IOPL, protection mode and gate
type open. The rows cover the following ordinary paths.

- [PUSHFD and POPFD](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=80) exclude RF and VM. The explicit
  exceptions in §3.8 take precedence over the short instruction summary.
  [Protected POPF](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=149) checks CPL against IOPL for IF.
  Only CPL zero can write IOPL. Include all 16 CPL/IOPL pairs and a
  real-address path. A [dword IRET](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=311) also restores
  RF and can restore VM subject to privilege.
- [Interrupt and trap gates](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=160) both clear TF. Only
  the interrupt gate clears IF. [Gate width](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=308)
  selects the saved status image. [Fault entry](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=201)
  forces the saved RF bit. INTO reads OF on every path, including the
  path that never builds a frame.
- [ARPL](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=263) changes the destination only when its RPL
  must increase. [Lean](lean/Proofs/GuardedAccess.lean) proves this
  from the two low bits and rules out a write for a self-comparison.
  [XCHG](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=409) with a memory operand locks the bus
  independently of a LOCK prefix. Register exchange has no such effect.

The flag projection covers normal, same-level saves and returns. It does
not resolve descriptors, stack switches, task returns, VM86 transitions,
ambient debugging or protection faults. An input to the gate decision
does not establish the actual frame size.
