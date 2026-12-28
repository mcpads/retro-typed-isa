//! IBM I-form and B-form. The AA bit selects zero or the address of this
//! instruction as the base. The LK bit is independent of representability.
use powerpc_gekko_750cl::{
    BranchOptions, ConditionRegisterBit, Instruction, InstructionForm as F, InstructionModifiers,
    Operand as O, encode_750cl_word, encode_gekko_word,
};

fn lower(conditional: bool) {
    let pc = kani::any::<u32>() & !3;
    let target: u32 = kani::any();
    let absolute: bool = kani::any();
    let link: bool = kani::any();
    let bo = kani::any::<u8>() & 31;
    let bi = kani::any::<u8>() & 31;
    let flags = InstructionModifiers {
        link,
        absolute,
        ..Default::default()
    };
    let address = O::BranchTarget(target);
    let op = if conditional {
        Instruction::with_modifiers(
            F::Bc,
            flags,
            [
                O::BranchOptions(BranchOptions::new(bo).unwrap()),
                O::ConditionRegisterBit(ConditionRegisterBit::new(bi).unwrap()),
                address,
            ],
        )
    } else {
        Instruction::with_modifiers(F::B, flags, [address])
    }
    .unwrap();

    let base = if absolute { 0 } else { pc };
    let difference = i64::from(target) - i64::from(base);
    let limit = if conditional { 1 << 15 } else { 1 << 25 };
    let fits = |d: i64| (-limit..limit).contains(&d);
    let valid = target % 4 == 0
        && (fits(difference) || fits(difference + (1 << 32)) || fits(difference - (1 << 32)));
    let a = encode_gekko_word(&op, pc);
    let b = encode_750cl_word(&op, pc);
    assert_eq!(a.is_ok(), valid);
    assert_eq!(b.is_ok(), valid);
    if valid {
        let prefix = if conditional {
            0x4000_0000 | (u32::from(bo) << 21) | (u32::from(bi) << 16)
        } else {
            0x4800_0000
        };
        let field = difference.rem_euclid(2 * limit) as u32;
        let word = prefix | field | (u32::from(absolute) << 1) | u32::from(link);
        assert_eq!(a.unwrap(), word);
        assert_eq!(b.unwrap(), word);
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn i_form() {
    lower(false);
}

#[kani::proof]
#[kani::unwind(6)]
fn b_form() {
    lower(true);
}

// IBM 750CL, Tables 2-19 and 2-20. Each symbolic operand selects a
// direction, an index, an element count and a signed displacement.
// Keep the bytes in an arbitrary legal GQR configuration independent
// except where the two instructions read the same type field.
#[kani::proof]
#[kani::unwind(3)]
fn power_quantized_overlap() {
    use powerpc_gekko_750cl::{
        Location, MemoryAddress, MemoryLocation, MemoryWidth, PairedSingleWidth, PowerPc750Cl,
        QuantizationRegister, QuantizationSource as Q,
    };
    use typed_isa_core::{StaticSemantics, StorageRelation::*};
    fn data() -> (Location, u8, i32, i32) {
        let selector = kani::any::<u8>() & 15;
        let register = QuantizationRegister::new(selector & 7).unwrap();
        let source = if selector < 8 {
            Q::Load(register)
        } else {
            Q::Store(register)
        };
        let single: bool = kani::any();
        let offset = kani::any::<i16>() >> 4;
        let location = Location::Memory(MemoryLocation {
            address: MemoryAddress::BaseOffset { base: None, offset },
            width: MemoryWidth::Quantized {
                source,
                width: if single {
                    PairedSingleWidth::Single
                } else {
                    PairedSingleWidth::Pair
                },
            },
        });
        (
            location,
            selector,
            i32::from(offset),
            if single { 1 } else { 2 },
        )
    }
    let (a, i, x, n) = data();
    let (b, j, y, m) = data();
    let pair = |sa: i32, sb: i32| {
        let last_a = x + sa * n - 1;
        let last_b = y + sb * m - 1;
        if x == y && last_a == last_b {
            1
        } else if x > last_b || y > last_a {
            2
        } else {
            4
        }
    };
    let shared = pair(1, 1) | pair(2, 2) | pair(4, 4);
    let distinct = pair(1, 2) | pair(1, 4) | pair(2, 1) | pair(2, 4) | pair(4, 1) | pair(4, 2);
    let possible = shared | if i == j { 0 } else { distinct };
    let expected = match possible {
        1 => Same,
        2 => Disjoint,
        4 => Overlapping,
        _ => Unknown,
    };
    assert_eq!(PowerPc750Cl::storage_relation(&a, &b), expected);
}
