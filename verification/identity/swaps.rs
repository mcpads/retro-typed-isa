//! One pair per selected profile, in wire byte order. The named
//! fixture supplies both typed expectations at the selected PC.
use super::controls::Controls;

#[test]
fn codec_controls() {
    let mut controls = Controls::default();
    // VMMUL.P left M020 or M002
    controls.challenge::<allegrex::Allegrex>(
        super::vfpu::vmmul_submatrix_positions,
        0x0880_0000,
        [&[0x84, 0x60, 0x08, 0xf0], &[0x84, 0x22, 0x08, 0xf0]],
    );
    // BL high signed field
    controls.challenge::<arm7tdmi::Arm7TdmiThumb>(
        super::arm::thumb_branch_pairs,
        0x0400_0000,
        [&[0xff, 0xf7, 0x2a, 0xf9], &[0x00, 0xf0, 0x2a, 0xf9]],
    );
    // BL or BLX
    controls.challenge::<arm946e_s::Arm946EsThumb>(
        super::arm::thumb_branch_pairs,
        0x0400_0000,
        [&[0x00, 0xf0, 0x2a, 0xf9], &[0x00, 0xf0, 0x2a, 0xe9]],
    );
    // TIA or TAI
    let [a, b] = controls.challenge::<huc6280::HuC6280>(
        super::mos::huc6280_block_fields_ports_and_bit_numbers,
        0x8000,
        [
            &[0xe3, 0x91, 0x23, 0x58, 0xa7, 0x61, 0xc5],
            &[0xf3, 0x91, 0x23, 0x58, 0xa7, 0x61, 0xc5],
        ],
    );
    assert_ne!(a.form(), b.form());
    // overridden SIB scale 4 or 2 with disp32
    let [a, b] = controls.challenge::<i386::I386Code16>(
        super::intel::scaled_index_and_base_fields,
        i386::CodeLocation::new(0, 0x1000),
        [
            &[0x66, 0x67, 0x8b, 0x9c, 0xb5, 0x45, 0x23, 0x01, 0x89],
            &[0x66, 0x67, 0x8b, 0x9c, 0x75, 0x45, 0x23, 0x01, 0x89],
        ],
    );
    assert_ne!(a.operands(), b.operands());
    // native SIB base EBP or EBX with disp8
    let [a, b] = controls.challenge::<i386::I386Code32>(
        super::intel::scaled_index_and_base_fields,
        i386::CodeLocation::new(0, 0x1000),
        [&[0x8b, 0x5c, 0xb5, 0xbf], &[0x8b, 0x5c, 0xb3, 0xbf]],
    );
    assert_ne!(a.operands(), b.operands());
    // ps_merge01 or ps_merge10
    controls.challenge::<powerpc_gekko_750cl::PowerPc750Cl>(
        super::powerpc::floating_and_paired_arithmetic,
        0,
        [&[0x11, 0x23, 0x2c, 0x60], &[0x11, 0x23, 0x2c, 0xa0]],
    );
    // ps_muls0 or ps_muls1
    controls.challenge::<powerpc_gekko_750cl::PowerPcGekko>(
        super::powerpc::floating_and_paired_arithmetic,
        0,
        [&[0x11, 0x23, 0x01, 0xd8], &[0x11, 0x23, 0x01, 0xda]],
    );
    // MVMVA matrix and vector field order
    controls.challenge::<psx_r3000a::PsxR3000A>(
        super::psx::gte_real_and_fake_commands,
        0x8001_0000,
        [&[0x12, 0x00, 0x02, 0x4a], &[0x12, 0x80, 0x00, 0x4a]],
    );
    // MAC.W source order
    controls.challenge::<sh2::Sh2>(
        super::superh::sh2_word_and_operand_fields,
        0x1000,
        [&[0x41, 0x2f], &[0x42, 0x1f]],
    );
    // FMOV FR source and destination
    controls.challenge::<sh4::Sh4Pr0Sz0>(
        super::superh::sh4_words::every_word_in_every_precision_and_transfer_mode,
        0x1000,
        [&[0x2c, 0xf1], &[0x1c, 0xf2]],
    );
    // FMOV indexed DR or XD
    controls.challenge::<sh4::Sh4Pr0Sz1>(
        super::superh::sh4_words::every_word_in_every_precision_and_transfer_mode,
        0x1000,
        [&[0x06, 0xf0], &[0x06, 0xf1]],
    );
    // FCNVSD or FCNVDS
    controls.challenge::<sh4::Sh4Pr1Sz0>(
        super::superh::sh4_words::every_word_in_every_precision_and_transfer_mode,
        0x1000,
        [&[0xad, 0xf0], &[0xbd, 0xf0]],
    );
    // JSR or JMP in the integer subset
    controls.challenge::<sh4::Sh4Pr1Sz1>(
        super::superh::sh4_words::every_word_in_every_precision_and_transfer_mode,
        0x1000,
        [&[0x0b, 0x43], &[0x2b, 0x43]],
    );
    // BIT 0 or 7 on (HL)
    controls.challenge::<sm83::Sm83>(
        super::game_boy::sm83_primary_and_cb,
        0x4000,
        [&[0xcb, 0x46], &[0xcb, 0x7e]],
    );
    // TEST1 or SET1
    controls.challenge::<v30::V30>(
        super::nec::native_nibble_bit_and_bitfield_operations,
        v30::CodeLocation {
            seg: 0,
            off: 0x1000,
        },
        [&[0x0f, 0x18, 0xc0, 0x06], &[0x0f, 0x1c, 0xc0, 0x06]],
    );
    // BP+SI or BP+DI
    controls.challenge::<v30mz::V30Mz>(
        super::nec::v30mz_modrm_direction_width_and_groups,
        v30::CodeLocation {
            seg: 0,
            off: 0x1000,
        },
        [&[0x01, 0x42, 0xd5], &[0x01, 0x43, 0xd5]],
    );
    // EIPC or EIPSW
    controls.challenge::<v810::V810>(
        super::v810::first_halfword_partition,
        0x1000,
        [&[0x60, 0x70], &[0x61, 0x70]],
    );
    // even registers CVT.W.S or CVT.L.S
    controls.challenge::<vr4300::Vr4300Fr0>(
        super::mips_float::vr4300_formats_and_rounding,
        0x8000_0000,
        [&[0x46, 0x00, 0x21, 0xa4], &[0x46, 0x00, 0x21, 0xa5]],
    );
    // odd registers ROUND.L.D or TRUNC.L.D
    controls.challenge::<vr4300::Vr4300Fr1>(
        super::mips_float::vr4300_formats_and_rounding,
        0x8000_0000,
        [&[0x46, 0x20, 0x19, 0xc8], &[0x46, 0x20, 0x19, 0xc9]],
    );
    // MVN destination and source
    controls.challenge::<w65c816::W65C816M16X16>(
        super::mos::w65c816_block_move_destination_first,
        w65c816::CodeLocation::new(3, 0x8000),
        [&[0x54, 0x7e, 0x01], &[0x54, 0x01, 0x7e]],
    );
    controls.finished([
        "allegrex",
        "arm7tdmi-thumb-le",
        "arm946e-s-thumb-le",
        "huc6280",
        "i386-code16",
        "i386-code32",
        "powerpc-750cl",
        "powerpc-gekko",
        "psx-r3000a",
        "sh2",
        "sh4-pr0-sz0-le",
        "sh4-pr0-sz1-le",
        "sh4-pr1-sz0-le",
        "sh4-pr1-sz1-le",
        "sm83",
        "v30",
        "v30mz",
        "v810",
        "vr4300-fr0-be",
        "vr4300-fr1-be",
        "w65c816-m16-x16",
    ]);
}
