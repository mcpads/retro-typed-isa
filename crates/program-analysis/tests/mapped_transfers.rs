//! Independently assigned physical addresses. A read comes before the
//! write of its own iteration. See verification/mapped-transfers.md.
#![cfg(any(feature = "z80-core", feature = "w65c816", feature = "huc6280"))]
use program_analysis::ByteSpan;
#[cfg(any(feature = "z80-core", feature = "huc6280"))]
use program_analysis::memory::{
    Policy,
    block::{MappedViolation, Phase},
};

#[cfg(feature = "z80-core")]
use program_analysis::memory::StorageError;
use program_analysis::memory::{StorageWindow, block::Block};

fn span(first: u32, n: u32) -> ByteSpan {
    ByteSpan::new(first, n).unwrap()
}
fn window(first: u32, n: u32, space: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: span(first, n),
        space,
        offset,
    }
}

#[cfg(feature = "z80-core")]
mod zilog {
    use super::*;
    use program_analysis::memory::{Image, ImagePart, MappedError, StorageTarget, block::Z80Entry};
    use z80::{
        ByteRegister::*,
        Instruction as I,
        Location::ByteRegister as Reg,
        Register16::{Bc, De, Hl},
        Z80,
    };
    fn transfer(op: I) -> Block {
        Block::z80(
            &op,
            Z80Entry {
                hl: 0x1000,
                de: Some(0xc000),
                bc: 4,
            },
        )
        .unwrap()
    }
    #[test]
    fn distinct_addresses_alias_but_distinct_spaces_do_not() {
        let b = transfer(I::Ldir);
        assert!(!b.overlaps());
        let src = window(0x1000, 4, 1, 0);
        let dst = window(0xc000, 4, 1, 1);
        let interference = b.first_mapped_dependency(&[dst, src]).unwrap().unwrap();
        assert_eq!((interference.space, interference.offset), (1, 1));
        assert_eq!(interference.reader.phase, Phase::Payload(1));
        assert_eq!(interference.writer.phase, Phase::Payload(0));
        assert_eq!(interference.writer.access.bytes.first(), 0xc000);
        assert_eq!(interference.reader.access.bytes.first(), 0x1001);
        for other in [
            StorageWindow { space: 2, ..dst },
            StorageWindow { offset: 0, ..dst },
        ] {
            assert_eq!(b.first_mapped_dependency(&[src, other]), Ok(None));
        }
        // A positive early witness does not excuse an unmapped later byte.
        assert_eq!(
            b.first_mapped_dependency(&[src, window(0xc000, 3, 1, 1)]),
            Err(StorageError::Unmapped(0xc003))
        );
        assert_eq!(
            transfer(I::Cpir).first_mapped_dependency(&[window(0x1000, 3, 1, 0)]),
            Err(StorageError::Unmapped(0x1003))
        );
        assert!(matches!(
            b.first_mapped_dependency(&[src, src]),
            Err(StorageError::Windows(_))
        ));
        assert_eq!(
            b.first_mapped_dependency(&[
                src,
                StorageWindow {
                    offset: u32::MAX,
                    ..dst
                }
            ]),
            Err(StorageError::Overflow(1))
        );
    }

    #[test]
    fn a_protected_mirror_is_not_a_dependency_or_a_direct_write() {
        let b = transfer(I::Ldir);
        let windows = [
            window(0x1000, 4, 1, 0),
            window(0xc000, 4, 2, u32::MAX - 3),
            window(0x9000, 1, 2, u32::MAX),
        ];
        let p = Policy {
            readable: &[span(0x1000, 4)],
            writable: &[span(0xc000, 4)],
            protected: &[span(0x9000, 1)],
        };
        assert_eq!(b.first_mapped_dependency(&windows), Ok(None));
        b.verify_memory(&p).unwrap();
        assert!(
            matches!(b.verify_mapped_memory(&windows,&p),Err(MappedViolation::Alias{event,region:0,alias:0x9000})
            if event.phase==Phase::Payload(3))
        );
        assert!(matches!(
            b.verify_mapped_memory(&windows[..2], &p),
            Err(MappedViolation::Storage(StorageError::Unmapped(0x9000)))
        ));
        assert!(matches!(
            b.verify_mapped_memory(&windows, &Policy { writable: &[], ..p }),
            Err(MappedViolation::Logical(_))
        ));
    }

    #[test]
    fn code_aliases_cover_both_the_last_iteration_and_the_ordinary_successor() {
        let code = [
            (0, I::LdRRImm(Hl, 0x1000)),
            (3, I::LdRRImm(De, 0xc000)),
            (6, I::LdRRImm(Bc, 4)),
            (9, I::Ldir),
            (11, I::LdDEA),
            (0x7400, I::Nop),
        ];
        let p = Policy {
            readable: &[span(0x1000, 4)],
            writable: &[span(0xc000, 5)],
            protected: &[],
        };
        let regs = [Reg(H), Reg(L), Reg(B), Reg(C), Reg(D), Reg(E)];
        let image = Image::<Z80>::new(&code).prepare().unwrap();
        let logical = image.verify_repeats(0, &regs, &[], &p).unwrap();
        for (offset, expected) in [(3, Some((3, 7))), (4, Some((4, 0))), (5, None)] {
            let map = image
                .map_storage(
                    &[
                        window(0, 12, 9, 0),
                        window(0xc000, 5, 2, 0),
                        window(0x7400, 1, 2, offset),
                        window(0x1000, 4, 1, 0),
                    ],
                    &p,
                )
                .unwrap();
            assert_eq!(
                map.first_dependency(logical.blocks(3).unwrap()[0]),
                Ok(None)
            );
            let check = map.verify_repeats(0, &regs, &[]);
            if let Some((i, j)) = expected {
                assert!(
                    matches!(check,Err(MappedError::Alias{input,operand,alias:0x7400,
                    target:StorageTarget::Image(ImagePart::Instruction(5)),..}) if (input,operand)==(i,j))
                );
            } else {
                check.unwrap();
            }
        }
    }
}

#[cfg(feature = "huc6280")]
mod hudson {
    use super::*;
    use program_analysis::memory::block::Saved::{A, X, Y};
    fn transfer(op: u8) -> Block {
        let ins = huc6280::decode_bytes(&[op, 0, 0x10, 0, 0x30, 3, 0]).unwrap();
        Block::huc6280(&ins, 2).unwrap()
    }
    #[test]
    fn an_aliased_save_affects_the_previous_registers_restore() {
        // Y is pushed at 2102, A at 2101, X at 2100. The same byte
        // backs all three. X sees its intended save. A first sees X.
        let map = [
            window(0x1000, 3, 1, 0),
            window(0x3000, 3, 2, 0),
            window(0x2100, 1, 3, 0),
            window(0x2101, 1, 3, 0),
            window(0x2102, 1, 3, 0),
        ];
        let b = transfer(0x73);
        let p = Policy {
            readable: &[span(0x1000, 3), span(0x2100, 3)],
            writable: &[span(0x3000, 3), span(0x2100, 3)],
            protected: &[],
        };
        b.verify_mapped_memory(&map, &p).unwrap();
        let d = b.first_mapped_dependency(&map).unwrap().unwrap();
        assert_eq!(
            (d.writer.phase, d.reader.phase),
            (Phase::Save(X), Phase::Restore(A))
        );
        let mut other = map;
        other[3].space = 4;
        let d = b.first_mapped_dependency(&other).unwrap().unwrap();
        assert_eq!(
            (d.writer.phase, d.reader.phase),
            (Phase::Save(X), Phase::Restore(Y))
        );
        // A separate protected mirror also denies an implicit push.
        other[4].space = 1;
        assert!(
            matches!(b.verify_mapped_memory(&other,&Policy{protected:&[span(0x1000,1)],..p}),
            Err(MappedViolation::Alias{event,alias:0x1000,..}) if event.phase==Phase::Save(Y))
        );
    }

    #[test]
    fn only_the_ascending_third_write_reaches_the_saved_x() {
        // The destination starts at offset 4. TIA visits 4,5,4 and
        // TII visits 4,5,6. The latter reaches X just before its pull.
        let windows = [
            window(0x1000, 3, 1, 0),
            window(0x3000, 3, 2, 4),
            window(0x2100, 1, 2, 6),
            window(0x2101, 2, 3, 0),
        ];
        assert_eq!(transfer(0xe3).first_mapped_dependency(&windows), Ok(None));
        let conflict = transfer(0x73)
            .first_mapped_dependency(&windows)
            .unwrap()
            .unwrap();
        assert_eq!((conflict.space, conflict.offset), (2, 6));
        assert_eq!(conflict.writer.phase, Phase::Payload(2));
        assert_eq!(conflict.reader.phase, Phase::Restore(X));
        assert_eq!(conflict.writer.access.bytes.first(), 0x3002);
        assert_eq!(conflict.reader.access.bytes.first(), 0x2100);
    }

    #[test]
    fn save_and_first_repeated_writer_remain_distinct() {
        let tin = transfer(0xd3);
        let stack = window(0x2100, 3, 1, 0);
        let dst = window(0x3000, 1, 2, 2);
        let src = window(0x1000, 3, 2, 0);
        let d = tin
            .first_mapped_dependency(&[src, dst, stack])
            .unwrap()
            .unwrap();
        assert_eq!(
            (d.writer.phase, d.reader.phase),
            (Phase::Payload(0), Phase::Payload(2))
        );
        let d = tin
            .first_mapped_dependency(&[src, StorageWindow { space: 1, ..dst }, stack])
            .unwrap()
            .unwrap();
        assert_eq!(
            (d.writer.phase, d.reader.phase),
            (Phase::Payload(0), Phase::Restore(Y))
        );
        let d = tin
            .first_mapped_dependency(&[StorageWindow { space: 1, ..src }, dst, stack])
            .unwrap()
            .unwrap();
        assert_eq!(
            (d.writer.phase, d.reader.phase),
            (Phase::Save(X), Phase::Payload(0))
        );
    }
}

#[cfg(feature = "w65c816")]
#[test]
fn wrapped_indices_reach_a_mirror_in_another_bank() {
    use program_analysis::memory::block::W65Entry;
    use w65c816::{CpuMode, decode_bytes};
    let mode = CpuMode::NATIVE_M16_X8;
    let op = decode_bytes(&[0x54, 0x34, 0x12], mode.widths())
        .unwrap()
        .instruction;
    let b = Block::w65c816(
        &op,
        W65Entry {
            mode,
            c: 2,
            x: 255,
            y: 0,
        },
    )
    .unwrap();
    let windows = [window(0x120000, 0x100, 1, 0), window(0x340000, 0x100, 1, 0)];
    let d = b.first_mapped_dependency(&windows).unwrap().unwrap();
    assert_eq!(d.reader.access.bytes.first(), 0x120000);
    assert_eq!(d.writer.access.bytes.first(), 0x340000);
    assert_eq!((d.space, d.offset), (1, 0));
}
