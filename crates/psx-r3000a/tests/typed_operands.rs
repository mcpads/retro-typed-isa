//! IDT R30xx Appendix A, instruction formats, branches and jumps.
use psx_r3000a::{Instruction as I, PsxR3000A as Cpu, Register as R};
use typed_isa_core::StaticSemantics;

#[test]
fn typed_fields_are_checked_before_building_storage_locations() {
    for rd in [0, 3, 31, 32, 255] {
        for i in [
            I::Mfc0 { rt: R::A0, rd },
            I::Mtc2 { rt: R::T1, rd },
            I::Cfc2 { rt: R::T0, rd },
            I::Swc2 {
                base: R::SP,
                rt: rd,
                offset: 4,
            },
        ] {
            // COP0 index 0 traps even though the field fits.
            let valid = rd < 32 && !matches!(i, I::Mfc0 { rd: 0, .. });
            assert_eq!(Cpu::semantics(&i, &0).is_ok(), valid);
            assert!(!i.has_delay_slot());
            if rd >= 32 {
                assert_eq!(i.written_gpr(), None);
            }
        }
    }
}

#[test]
fn shift_and_system_codes_must_fit_the_encoded_field() {
    for shift in [0, 31, 32, 255] {
        let i = I::Sra {
            rt: R::A0,
            rd: R::V0,
            shift,
        };
        assert_eq!(Cpu::semantics(&i, &0).is_ok(), shift < 32);
        assert_eq!(i.written_gpr(), (shift < 32).then_some(R::V0));
    }
    for code in [0, 0xf_ffff, 0x10_0000, u32::MAX] {
        for i in [I::Break { code }, I::Syscall { code }] {
            assert_eq!(Cpu::semantics(&i, &0).is_ok(), code < 1 << 20);
        }
    }
}

#[test]
fn placement_checks_do_not_assume_address_zero_for_unplaced_queries() {
    let pc = 0x8fff_fffc;
    for (target, valid) in [
        (0x8fff_fffc, false),
        (0x9000_0000, true),
        (0x9000_0001, false),
        (0x9fff_fffc, true),
        (0xa000_0000, false),
    ] {
        let i = I::Jal { target };
        assert_eq!(Cpu::semantics(&i, &pc).is_ok(), valid);
        assert!(i.has_delay_slot());
        assert_eq!(i.written_gpr(), (target & 3 == 0).then_some(R::RA));
    }
    for (target, valid) in [
        (0xfffd_fffc, false),
        (0xfffe_0000, true),
        (0x1_fffc, true),
        (0x2_0000, false),
    ] {
        let i = I::Bltzal {
            rs: R::ZERO,
            target,
        };
        assert_eq!(Cpu::semantics(&i, &0xffff_fffc).is_ok(), valid);
        assert_eq!(i.written_gpr(), Some(R::RA));
        assert!(i.has_delay_slot());
    }
}
