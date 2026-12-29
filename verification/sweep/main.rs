//! Long-running products kept separate from the routine comparison.
#[path = "../pair.rs"]
mod pair;
use pair::check;

#[cfg(feature = "analysis")]
mod arm_blocks;

#[path = "../nec_address.rs"]
mod nec_address;
mod wdc;

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn nec_all_modrm_words() {
    nec_address::addresses(true);
}

#[path = "../v810_words.rs"]
mod v810_words;

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn v810_all_second_halfwords() {
    let mut admitted = 0u32;
    for first in 0xa000..=u16::MAX {
        for second in 0..=u16::MAX {
            admitted += u32::from(v810_words::verify(first, second));
        }
    }
    // Six immediate and thirteen transfer forms, two signed even
    // jumps and eight extended operations with zero RFU fields.
    assert_eq!(admitted, 19 * 1024 * 65536 + 2 * 1024 * 32768 + 8 * 1024);
}

#[path = "../tlcs_addresses.rs"]
mod tlcs_addresses;

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn tlcs_all_direct24_and_register_displacements() {
    tlcs_addresses::memory(true);
}

#[path = "../powerpc.rs"]
mod powerpc;

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn powerpc_all_quantized_offsets() {
    powerpc::quantized_offsets(true);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn powerpc_floating_sweep() {
    powerpc::floating(true);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn powerpc_primary_sweep() {
    powerpc::primary(true);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn powerpc_extended_sweep() {
    powerpc::extended(true);
}

#[path = "../mips.rs"]
mod mips;
#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn psx_sweep() {
    mips::psx(true);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn vr4300_except_cop1_sweep() {
    mips::vr4300(true);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn ee_except_cop1_cop2_sweep() {
    mips::ee(true);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn allegrex_vfpu_sweep() {
    mips::vfpu(true);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn allegrex_except_cop1_vfpu_sweep() {
    mips::allegrex(true);
}

#[path = "../arm_words.rs"]
mod arm_words;

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn arm_arithmetic_and_transfer_sweep() {
    for group in 0..4 {
        arm_words::group(group, true);
    }
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn arm_block_branch_and_coprocessor_sweep() {
    for group in 4..8 {
        arm_words::group(group, true);
    }
}

#[path = "../mc68000.rs"]
mod mc68000;

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn mc68000_all_extension_positions() {
    mc68000::verify(true);
}

#[path = "../intel.rs"]
mod intel_map;

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn i386_modrm_map() {
    intel_map::verify(true);
}

#[path = "../nec_prefix.rs"]
mod nec_prefix;
#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn nec_string_prefixes() {
    nec_prefix::strings(true);
}

#[path = "../tlcs_families.rs"]
mod tlcs_families;
#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn tlcs_memory_selectors() {
    tlcs_families::addresses(true);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn tlcs_register_selectors() {
    tlcs_families::registers(true);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn tlcs_primary_fields() {
    tlcs_families::primary_fields(true);
}

#[path = "../nec_map.rs"]
mod nec_map;
#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn nec_opcode_map() {
    nec_map::verify(true);
}
