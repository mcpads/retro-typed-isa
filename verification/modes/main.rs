//! Cartesian products of operand fields for the selected encoding modes.
//! Keep the expected instruction independent of both production directions.
#[cfg(feature = "controls")]
#[path = "../controls/codec.rs"]
mod controls;
#[path = "../pair.rs"]
mod pair;
#[cfg(feature = "controls")]
mod swaps;
#[cfg(feature = "controls")]
use controls::check;
#[cfg(not(feature = "controls"))]
use pair::check;
use typed_isa_core::TypedIsa;

use pair::reject;

#[track_caller]
fn unencodable<P: TypedIsa>(pc: P::CodeLocation, instruction: P::Instruction) {
    let encoded = P::encode_one(&instruction, &pc);
    let form = P::form(&instruction);
    assert!(
        encoded.is_err() && form.is_err(),
        "{} at {pc:?}, unexpected {instruction:?} -> {encoded:02x?}, {form:?}",
        P::PROFILE_ID
    );
}

mod arm;
mod arm32;
mod byte;
mod cop1;
mod ee_bytes;
mod ee_storage;
mod intel;
mod m68k;
mod mos;
mod nec;
mod psp_prefix;
mod psp_slots;
mod sh4_banks;
mod superh_slots;
mod tlcs;
mod vfpu_conditions;
mod vfpu_repeat;
mod vfpu_storage;
mod vr;

#[path = "../nec_address.rs"]
mod nec_address;
#[path = "../tlcs_addresses.rs"]
mod tlcs_addresses;

#[path = "../powerpc.rs"]
mod powerpc;

#[test]
fn powerpc_quantized_offsets() {
    powerpc::quantized_offsets(false);
}

#[test]
fn powerpc_floating_modes() {
    powerpc::floating(false);
}

#[test]
fn powerpc_primary_modes() {
    powerpc::primary(false);
}

#[test]
fn powerpc_extended_modes() {
    powerpc::extended(false);
}

#[path = "../mips.rs"]
mod mips;
#[test]
fn psx_modes() {
    mips::psx(false);
}

#[test]
fn vr4300_except_cop1_modes() {
    mips::vr4300(false);
}

mod vu;
mod vu_effects;

#[test]
fn ee_except_cop1_cop2_modes() {
    mips::ee(false);
}

#[test]
fn allegrex_vfpu_modes() {
    mips::vfpu(false);
}

#[test]
fn allegrex_except_cop1_vfpu_modes() {
    mips::allegrex(false);
}

#[path = "../arm_words.rs"]
mod arm_words;

#[test]
fn arm_condition_and_selector_boundaries() {
    for group in 0..8 {
        arm_words::group(group, false);
    }
}

#[path = "../intel.rs"]
mod intel_map;

#[test]
fn i386_modrm_map() {
    intel_map::verify(false);
}

#[path = "../nec_prefix.rs"]
mod nec_prefix;
#[test]
fn nec_string_prefixes() {
    nec_prefix::strings(false);
}

#[path = "../tlcs_families.rs"]
mod tlcs_families;
#[test]
fn tlcs_memory_selectors() {
    tlcs_families::addresses(false);
}

#[test]
fn tlcs_register_selectors() {
    tlcs_families::registers(false);
}

#[test]
fn tlcs_primary_fields() {
    tlcs_families::primary_fields(false);
}

#[path = "../nec_map.rs"]
mod nec_map;
#[test]
fn nec_opcode_map() {
    nec_map::verify(false);
}
mod forms;
mod interrupts;
mod m68k_state;
mod mips_slots;
mod powerpc_lanes;
mod stack;
mod v810;
