# Interworking, delay slots and split fields

[Run the checks](README.md#run-the-checks) · [Address models](addresses.md)

The [input generators](lean/AddressInputs/Risc.lean) and the Rust receivers
enumerate the domains independently. For a large field, a bit case sets
one bit or clears one bit in an otherwise full field, plus zero and all ones.
A split-field sweep pairs every high part with both extreme low parts.
It pairs every other low part with the high parts just below and at the
sign transition. Kani uses symbolic inputs separately.

## VR4300 and R5900

[J and JAL in the VR4300 manual](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=435)
take their region from the delay slot. The 64-bit equation uses bits
63 through 28, so a carry past bit 31 must survive. [MipsSlot](lean/Proofs/MipsSlot.lean)
proves region and index recovery, checked branch lowering and rejection
when the slot itself cannot be represented. The VR4300 profile checks
the slot and branch destination. Its sequential successor after the
slot uses wrapping arithmetic. The [EE version](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Instruction_Set_Manual.pdf#page=65)
uses [32-bit modular arithmetic](lean/Proofs/MipsJump.lean).

The [stream](lean/AddressInputs/Mips.lean) and [comparison](compare/addresses/wide_mips.rs)
exercise the two VR4300 FR profiles in big endian and the R5900 in little
endian. They cover all signed 16-bit offsets of BEQ and BEQL a0,t0 where
PC + 4 carries into bit 32, plus boundary values at four other PCs.
[BEQL on VR4300](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=386)
and [BEQL on EE](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Instruction_Set_Manual.pdf#page=31)
annul the slot on the untaken path. J and JAL use 26-bit cases at seven
PCs, including the last word of a region and the address space. JAL
returns to PC + 8.

[Kani](kani/risc/mips.rs) varies every aligned PC, all register pairs
on BEQ, BNE, BEQL and BNEL, and both choices of J and JAL.
On VR4300 it checks decoding errors, fields, targets and
re-encoding for both FR settings and every displacement or index. On EE
it checks lowering for every 32-bit target, including invalid ones. The
bound of 48 covers the form lookup for these instructions.

## ARM7TDMI Thumb encoding

The [typed-input harnesses](kani/risc/thumb_encode.rs) start with operands
chosen independently of the decoder. They check `form`, the owned encoders
(`encode_thumb_bytes`, `encode_one`) and the [borrowed encoders](../reference/encoding.md)
(`with_unplaced`, `with_encoded`) separately against the [Thumb formats in ARM DDI 0100I](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=530)
and the [placement rules](../reference/profiles/arm.md#arm7tdmi).
The PC ranges over all unsigned 32-bit values.

- A7.1.42, .10, .26, .48 and .45 cover MOV immediate with every low
  register and byte, and AND, EOR, ORR and MUL with every low-register
  pair. Cases include [pre-v6 MUL conflicts](arm-multiply.md) and the final
  halfword. The [two-byte Thumb step](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=496)
  would take a sequential successor [past the address space](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=69).
- [A7.1.19](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=549)
  covers all 16 BX sources. Only BX PC needs word alignment. BX has no
  sequential edge.
- [A7.1.17](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=542)
  covers BL with every signed 32-bit byte displacement. The check reads
  both tags, recovers the distance using the [signed high and unsigned low fields](lean/Proofs/ThumbLink.lean)
  and requires both the pair and its destination to fit.
- The BX and BL destination checks quantify arbitrary initial bytes,
  both guards and capacities 0 through 5, with and without placement.
  They separately require the explicit bytes or signed distance, the
  untouched suffix on success, and the entire original buffer on error.

The error order is a profile contract. Check PC alignment first for
placed encoding, then displacement alignment, operand range or register
conflict, then placement extent and target. The harnesses check error
variants and numeric payloads, excluding diagnostic strings.

## ARM7TDMI Thumb source prefixes

[The stream checks](kani/risc/thumb_source.rs) start with raw fields.
MOVS varies the register, immediate, PC and two trailing bytes. The
BL check takes any high field, any second halfword, one arbitrary
following byte and a length from zero through five. At a fixed
interior PC the destination fits for every valid displacement.
The [two tags](lean/Proofs/ThumbLink.lean) and the signed high and
unsigned low contributions determine the expected instruction.
The callback must see exactly the required prefix on success and
must stay uncalled for a short input, an invalid second tag or a
rejected placement.

## ARM946E-S

[ARM BLX](https://wydawnictwo.btc.pl/wp-content/uploads/2024/11/arm_architecture_reference_manual.pdf#page=166)
uses PC + 8 and places the H bit below the signed 24-bit field in the
displacement. [Thumb BLX](https://wydawnictwo.btc.pl/wp-content/uploads/2024/11/arm_architecture_reference_manual.pdf#page=542)
uses a signed high part and an unsigned low part. The suffix low bit must
be clear. [Exchange](lean/Proofs/Exchange.lean) proves both bit layouts,
the ARM offset and the equivalence between word-aligning the Thumb base
and rounding down the final target.

The [comparison](compare/addresses/exchange.rs) covers the 25-bit ARM cases
at four PCs and the split 11 + 10 Thumb sweep at five PCs. Both directions
use Supervisor mode, change state on the target edge and retain the
caller's state on the return edge. Raw bytes can be valid when placement
fails. The checks include overflowing targets, a Thumb pair that cannot
fit and both extreme prefixes with every odd suffix.

[Kani](kani/risc/arm.rs) checks every ARM and legal Thumb immediate
encoding, exact bytes and the public relative target helper at every
32-bit PC, including misaligned PCs. The helper checks arithmetic and
alignment. Source extent and return sites are checked in the comparison.

## V810

[NEC U10082E §5.1](https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=38)
fixes displacement bit zero in formats III and IV. The strict codec
rejects a set bit even though the execution descriptions mask it.
[Bcond](https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=58),
[JAL](https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=73)
and [JR](https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=75)
use the instruction PC. The first halfword holds the high displacement bits.

[V810](lean/Proofs/V810.lean) proves the layouts and long jump inversion.
The [comparison](compare/addresses/v810.rs) sweeps every short selector
and field at four PCs, including an inert nonzero field on the never
condition. It also checks JR and JAL with a split 10 + 15 sweep.
[Kani](kani/risc/v810.rs) checks both long codecs for every field,
including rejection of a set low bit. Two separate harnesses check the
typed transfers for all even PCs and representable signed byte distances.

For [CHCW](../reference/profiles/v810.md), a separate harness in the
same file selects any byte of a 1-, 2- or 4-byte transfer, an arbitrary
32-bit value of the shared base register and a signed displacement.
It checks the aligned byte against the six 256-byte pages of the cache
image, including wrapping at the end of the address space. For an
unknown relation, low bytes 0 and 255 must witness different answers.

## Gekko and PowerPC 750CL

[Table 2-46 of the Gekko manual](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=113)
and [Table 2-49 of the 750CL manual](https://fail0verflow.com/media/files/ppc_750cl.pdf#page=110)
describe the branch forms. For [B](https://www.ibm.com/docs/en/aix/7.2.0?topic=set-b-branch-instruction)
and [BC](https://www.ibm.com/docs/en/aix/7.1.0?topic=set-bc-branch-conditional-instruction),
AA selects zero or the current instruction address. LK controls linking.
[PowerBranch](lean/Proofs/PowerBranch.lean) proves field separation,
target inversion and word alignment.

The [comparison](compare/addresses/power.rs) runs both profiles at three
PCs with all four AA/LK combinations. It uses all 14-bit BC fields for
BO=12, BI=2, bit cases for BC ignoring CR and CTR (BO=20, BI=0), and
24-bit cases for B. [Check each word codec directly](compare/power_words.rs)
against the same fields and typed operands as the byte codec. In
particular, the 750CL byte API can bypass the public word functions.
[Kani](kani/risc/power.rs) checks both word encoders
with any word-aligned PC, any target, both flags and the B or BC
form. BC varies all five bits of each BO and BI field. Out-of-range
and unaligned targets must fail.

The [paired-single checks](modes/powerpc_lanes.rs) use one bit for each
logical component. The [750CL overlap harness](kani/risc/power.rs)
uses two signed 12-bit offsets with zero base, all GQR indices, load or
store fields, and one or two elements. A shared type field requires the
same element width. Separate fields can choose 1, 2 or 4 bytes
independently. See the [profile](../reference/profiles/powerpc-gekko-750cl.md)
for the storage views.
