//! One pair per selected profile, in wire byte order. The named
//! fixture supplies both typed expectations at the selected PC.
use super::controls::Controls;

#[test]
fn codec_controls() {
    let mut controls = Controls::default();
    // STMDA or STMIA
    controls.challenge::<arm7tdmi::Arm7TdmiArm>(
        super::arm32::block_lists_and_writeback,
        0x0400_0000,
        [&[0x03, 0x00, 0x04, 0xe8], &[0x03, 0x00, 0x84, 0xe8]],
    );
    // second DSP halfword
    controls.challenge::<arm946e_s::Arm946EsArm>(
        super::arm32::multiply::dsp_register_fields_and_halves,
        0x0400_0000,
        [&[0x81, 0x32, 0x04, 0xe1], &[0xc1, 0x32, 0x04, 0xe1]],
    );
    // MOVEM predecrement mask
    controls.challenge::<m68000::Mc68000>(
        super::m68k::full_movem_masks,
        m68000::CodeLocation::new(0x1000),
        [&[0x48, 0xe7, 0x00, 0x01], &[0x48, 0xe7, 0x80, 0x00]],
    );
    // QMFC2 interlock
    controls.challenge::<r5900::R5900>(
        super::vu::entire_vu_macro_space,
        0x8fff_fffc,
        [&[0x00, 0x10, 0x21, 0x48], &[0x01, 0x10, 0x21, 0x48]],
    );
    // LDA indexed X or Y
    let [a, b] = controls.challenge::<rp2a03::Rp2A03>(
        super::mos::rp2a03_physical_selectors_and_operands,
        0x8000,
        [&[0xbd, 0x31, 0x95], &[0xb9, 0x31, 0x95]],
    );
    assert_ne!(a.form(), b.form());
    // LDC direction
    controls.challenge::<tlcs900h::Tlcs900H>(
        super::tlcs::control_register_access_width_and_direction,
        0,
        [&[0xc8, 0x2e, 0x22], &[0xc8, 0x2f, 0x22]],
    );
    // byte accumulator or index
    controls.challenge::<w65c816::W65C816M8X8>(
        super::mos::wdc_immediate_extent_and_bank_fields,
        w65c816::CodeLocation::new(0x81, 0x8000),
        [&[0xa9, 0x95], &[0xa2, 0x95]],
    );
    // wide LDY or LDX
    controls.challenge::<w65c816::W65C816M8X16>(
        super::mos::wdc_immediate_extent_and_bank_fields,
        w65c816::CodeLocation::new(0x81, 0x8000),
        [&[0xa0, 0x95, 0x31], &[0xa2, 0x95, 0x31]],
    );
    // wide LDA or CMP
    controls.challenge::<w65c816::W65C816M16X8>(
        super::mos::wdc_immediate_extent_and_bank_fields,
        w65c816::CodeLocation::new(0x81, 0x8000),
        [&[0xa9, 0x95, 0x31], &[0xc9, 0x95, 0x31]],
    );
    // IX or IY with displacement and data
    controls.challenge::<z80::Z80>(
        super::byte::z80_immediates_and_displaced_selectors,
        0x4000,
        [&[0xdd, 0x36, 0x80, 0x03], &[0xfd, 0x36, 0x80, 0x03]],
    );
    controls.finished([
        "arm7tdmi-arm-le",
        "arm946e-s-arm-le",
        "m68000",
        "r5900",
        "rp2a03",
        "tlcs900h",
        "w65c816-m8-x8",
        "w65c816-m8-x16",
        "w65c816-m16-x8",
        "z80",
    ]);
}
