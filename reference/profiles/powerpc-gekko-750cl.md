# Gekko and PowerPC 750CL

[Profile matrix](../../PROFILE_SEMANTICS.md#profile-matrix) · [Rust types](../../guides/setup.md#choose-a-profile-type) · [Static semantics](../../SEMANTICS.md)

Crate source for [`powerpc-gekko-750cl`](../../crates/powerpc-gekko-750cl/src/lib.rs)

**Profile boundary and state.** `PowerPcGekko` and `PowerPc750Cl` share
source-identical executable forms but have different special-purpose-register maps.
A direct code location is an aligned 32-bit address. The selected processor profile
owns SPR admission.

**Locations and flow.** Locations cover GPRs, FPRs, condition-register fields, XER
fields, LR, CTR, FPSCR fields, time-base and admitted SPRs, GQRs, and symbolic
memory. Update-address loads and stores, string/multiple transfers, record forms,
overflow forms, paired-single operations, and locked-cache forms expose their
implicit accesses. Flow covers conditional and unconditional relative or absolute
branches, link-producing transfers, LR/CTR indirect targets, synchronous traps and
system calls, and dedicated exception returns without delay slots. Return mnemonics
that alias branch-to-LR forms remain indirect branches at the ISA layer.

**Integer predicates.** The 32-bit processors reject L=1 in integer
compares. Valid compares copy XER.SO into the selected CR field.
TW and TWI test the union of signed and unsigned relations in TO.
The operands, including a sign-extended immediate, can make the trap
certain or impossible. Only a possible trap accesses the exception
save registers. Neither trap form nor TLBIE writes its input GPR.
See the instruction descriptions in the [Gekko manual](https://doc.kodewerx.org/documents/gekko_user_manual.pdf)
and [750CL manual](https://fail0verflow.com/media/files/ppc_750cl.pdf).

**Conditional operands.** In BCLR and BCCTR the branch test reads the
target register only on the taken path. A requested CTR decrement and
an LK update of LR happen on both paths. On BCLRL, the target is the
old LR. STWCX. always tests the reservation and updates CR0. Its store
and data operand depend on success. A register also used to form the
address is read even on failure. See [PowerPC Programming Environments,
BCLR and BCCTR](https://www.nxp.com/docs/en/user-guide/MPCFPE_AD_R1.pdf#page=438)
and [STWCX.](https://www.nxp.com/docs/en/user-guide/MPCFPE_AD_R1.pdf#page=661).

An OE instruction replaces XER.OV. An overflow sets XER.SO. Otherwise
SO keeps its value, and a recording form copies that value to CR0.
Subtracting a register from itself, including an optional borrow, can
only produce 0 or −1. See [XER, tables 2-1 and 2-6](https://www.nxp.com/docs/en/user-guide/MPCFPE_AD_R1.pdf#page=68).
[FSEL](https://www.nxp.com/docs/en/user-guide/MPCFPE_AD_R1.pdf#page=514)
always tests A and consumes the selected input. [PS_SEL](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=528)
applies that rule independently to each lane. Equal inputs or aliases
of the selector can turn a conditional read into an unconditional one.

**Cache lines.** Address registers select an indexed block. A load or
zero of that block may evict a different modified line. The latter is
`MemoryAddress::EvictedCacheBlock`. The fields identify the request and
cannot recover the old tag. Even a repeated request has `Unknown` storage
relation to a previous eviction. DCBST and DCBF can write a modified hit
to the requested address, whereas DCBI discards it. DCBT and DCBTST can
fetch the requested block and displace another. DCBZ_L operates on the
locked cache and can set HID2.DCHERR on a hit. Direct-store segments
can suppress data-cache operations. ICBI invalidates by virtual index.

See [Gekko table 2-57](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=122),
[750CL tables 2-60 and 2-65](https://fail0verflow.com/media/files/ppc_750cl.pdf#page=119)
and the [memory policy](../analysis/powerpc.md).

**Paired-single operands.** `Location::PairedSingle(fpr, lane)` names
PS0 or PS1. Each overlaps its containing FPR. The two lanes are disjoint.
The profile makes no conversion between a paired value and a double
([750CL p. 83](https://fail0verflow.com/media/files/ppc_750cl.pdf#page=83)).
Comparisons, merges, sums and scalar products read the selected lanes.
Both [sums](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=530)
add A.PS0 to B.PS1. C supplies the destination's other component.
A [W=1 store](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=497)
reads only PS0. A [W=1 load](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=493)
overwrites both components because it sets PS1 to 1.0. These facts
assume the paired instruction is enabled. Scalar instructions that
depend on HID2 retain whole-register effects.

**Status transfers.** `Location::FloatingStatusBit(BitIndex)` uses IBM
numbering (FX is bit 0). MCRFS reads the selected field and clears its
exception bits. MTFSB0/1 and MTFSF(I) omit reserved bit 20 and the
derived FEX and VX bits from direct writes. Changes to their inputs
can produce conditional summary writes. MTFSB1 may also set FX on a
0-to-1 exception transition. Rc copies field 0 into CR1 on floating
forms. Floating arithmetic still reports the whole FPSCR conservatively.
RFI reads the old MSR to retain bits outside the restore mask.
See [PowerPC Programming Environments, table 2-4](https://www.nxp.com/docs/en/user-guide/MPCFPE_AD_R1.pdf).

**References and classification.** Direct branch displacements form code targets;
absolute operands produce static references when the instruction form establishes an
address. Every word is classified under the selected processor profile, so an SPR
accepted by 750CL may remain outside Gekko.

**Storage details.** `GeneralRegisterRange.byte_len` counts register
bytes. LSWI clears the unused tail of the final GPR. Its memory reference
still counts only the requested bytes. Indexed string transfers depend on
XER[25–31] and can transfer zero bytes. LSWX leaves rD undefined in that
case. The register range is a possible write, so callers cannot assume
that the old value survives. Read and write SPR selectors for one time-base
half refer to the same storage. ECIWX and ECOWX read EAR.

UMMCR0–1, UPMC1–4 and USIA read the corresponding supervisor registers.
Their selectors are distinct but the storage is the same. Writes to SPR
943 and 959 are accepted for boot compatibility. They read the source
GPR without writing storage because neither processor implements USDA
or SDA. See [Gekko p. 2-7](https://doc.kodewerx.org/documents/gekko_user_manual.pdf)
and [750CL §2.1.1](https://fail0verflow.com/media/files/ppc_750cl.pdf).

`MemoryWidth::Quantized { width, source }` replaces the tuple form.
`Location::QuantizationFields(source)` reads the type and scale fields
for one direction. `QuantizationSource::Load(gqr)` selects the LD fields
and `QuantizationSource::Store(gqr)` selects the ST fields. Both views
overlap the corresponding whole GQR and its SPR alias. The storage comparison
checks all admitted element widths (1, 2 and 4 bytes). Two accesses share
the same choice only for the same register and direction. See the
[750CL manual, tables 2-19 and 2-20](https://fail0verflow.com/media/files/ppc_750cl.pdf).

**Semantic gate.** Shared instruction entries are checked against both primary
manuals, and processor-specific SPR effects use separate denominators.
Paired-single, quantized memory, condition-field, update-address, and link/CTR
effects are explicit.
