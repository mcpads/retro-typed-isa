//! Explicit entry values, instruction addresses and storage identities
//! from verification/guarded-image.md, independent of graph traversal.
#![cfg(any(feature = "arm7tdmi", feature = "sh2-core"))]

use program_analysis::{
    ByteSpan,
    memory::{Image, ImageError, ImagePart, Policy},
};

fn span(start: u32, n: u32) -> ByteSpan {
    ByteSpan::new(start, n).unwrap()
}

#[cfg(feature = "arm7tdmi")]
mod arm {
    use super::*;
    use arm7tdmi::{
        AnalysisPoint, Arm7TdmiArm, ArmInstruction, Location, ProcessorMode, Register,
        decode_arm_bytes,
    };
    use program_analysis::{
        alignment::Error,
        memory::{ImageRegion, MappedError, Reason, StorageTarget, StorageWindow, Violation},
    };
    use typed_isa_core::AccessKind::{Read, Write};

    const IRQ: AnalysisPoint = AnalysisPoint::arm(0x100, ProcessorMode::Irq);
    const ALL: Policy<'static> = Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    };
    fn r(n: u8) -> Location {
        Location::Register(IRQ.register_location(Register::new(n).unwrap()))
    }
    fn op(word: u32) -> ArmInstruction {
        decode_arm_bytes(&word.to_le_bytes()).unwrap()
    }
    fn swap() -> [(u32, ArmInstruction); 4] {
        [
            (0x104, op(0x1101_2093)), // SWPNE r2,r3,[r1]
            (0x180, op(0xe1a0_0000)), // detached MOV r0,r0
            (0x100, op(0xe350_0000)), // CMP r0,#0
            (0x108, op(0xe12f_ff1e)), // BX lr
        ]
    }
    fn window(at: u32, n: u32, offset: u32) -> StorageWindow {
        StorageWindow {
            logical: span(at, n),
            space: 1,
            offset,
        }
    }

    #[test]
    fn skipped_swap_needs_no_base_but_both_executing_operands_matter() {
        let code = swap();
        let image = Image::<Arm7TdmiArm>::new(&code)
            .with_literals(&[(0x1c0, [0; 4])])
            .prepare()
            .unwrap();
        let regs = [r(0), r(1)];
        let none = Policy::default();
        let skipped = image
            .verify_guarded(IRQ, &regs, &[(r(0), 0)], &none)
            .unwrap();
        assert_eq!(skipped.graph().opaque_exits().count(), 1);
        assert_eq!(skipped.graph().input_index(1), Some(0));
        assert_eq!(skipped.guarded().executes(1), Some(false));
        assert_eq!(skipped.guarded().memory_cases(1), Some(vec![]));
        for inputs in [&[(r(1), 0x200)][..], &[(r(1), 0x200), (r(0), 1)]] {
            let checked = image.verify_guarded(IRQ, &regs, inputs, &ALL).unwrap();
            let guarded = checked.guarded();
            let lists = guarded.memory_cases(1).unwrap();
            assert_eq!(lists.len(), 1);
            let accesses: Vec<_> = lists[0]
                .iter()
                .map(|op| (op.source.kind, op.bytes.unwrap()))
                .collect();
            assert_eq!(accesses, [(Read, span(0x200, 4)), (Write, span(0x200, 4))]);
        }
        assert!(image.verify(IRQ, &regs, &[(r(0), 0)], &none).is_err());
        assert!(matches!(
            image.verify_guarded(IRQ, &regs, &[], &ALL),
            Err(ImageError::Memory(Violation::Operand {
                input: 0,
                operand: 0,
                kind: Read,
                reason: Reason::Address(Error::Unresolved),
            }))
        ));
        for (addr, expected) in [
            (0x180, ImagePart::Instruction(1)),
            (0x1c0, ImagePart::Literal(0x1c0)),
        ] {
            for inputs in [&[(r(1), addr)][..], &[(r(1), addr), (r(0), 1)]] {
                assert!(matches!(
                    image.verify_guarded(IRQ, &regs, inputs, &ALL),
                    Err(ImageError::Write { input: 0, operand: 1, part, address })
                        if part == expected && address == addr
                ));
            }
        }
    }

    #[test]
    fn a_split_swap_checks_the_last_byte_and_every_kind_of_mirror() {
        let code = swap();
        let image = Image::<Arm7TdmiArm>::new(&code).prepare().unwrap();
        let regs = [r(0), r(1)];
        let inputs = [(r(1), 0x200)];
        let mut windows = [
            window(0x100, 12, 0),
            window(0x180, 4, 12),
            window(0x200, 3, 16),
            window(0x203, 1, 15),
            window(0x300, 1, 20),
        ];
        let gap = image.map_storage(&windows[..3], &ALL).unwrap();
        gap.verify_guarded(IRQ, &regs, &[(r(1), 0x200), (r(0), 0)])
            .unwrap();
        assert!(matches!(
            gap.verify_guarded(IRQ, &regs, &inputs),
            Err(MappedError::Unmapped {
                input: 0,
                operand: 1,
                address: 0x203
            })
        ));
        let mapped = image.map_storage(&windows, &ALL).unwrap();
        assert!(matches!(
            mapped.verify_guarded(IRQ, &regs, &inputs),
            Err(MappedError::Alias {
                input: 0,
                operand: 1,
                address: 0x203,
                alias: 0x183,
                target: StorageTarget::Image(ImagePart::Instruction(1))
            })
        ));
        windows[3].offset = 20;
        let policy = Policy {
            protected: &[span(0x300, 1)],
            ..ALL
        };
        let mapped = image.map_storage(&windows, &policy).unwrap();
        assert!(matches!(
            mapped.verify_guarded(IRQ, &regs, &inputs),
            Err(MappedError::Alias {
                input: 0,
                operand: 1,
                address: 0x203,
                alias: 0x300,
                target: StorageTarget::Protected(0)
            })
        ));
        let region = [ImageRegion {
            bytes: span(0x300, 1),
            exceptions: &[span(0x300, 1)],
        }];
        let with_region = Image::<Arm7TdmiArm>::new(&code)
            .with_regions(&region)
            .prepare()
            .unwrap();
        let mapped = with_region.map_storage(&windows, &ALL).unwrap();
        assert!(matches!(
            mapped.verify_guarded(IRQ, &regs, &inputs),
            Err(MappedError::Alias {
                input: 0,
                operand: 1,
                address: 0x203,
                alias: 0x300,
                target: StorageTarget::Image(ImagePart::Region(0))
            })
        ));
        windows[3].space = 2;
        with_region
            .map_storage(&windows, &policy)
            .unwrap()
            .verify_guarded(IRQ, &regs, &inputs)
            .unwrap();
    }

    #[test]
    fn an_exception_must_cover_the_whole_executing_write_in_each_region() {
        let code = swap();
        let regions = [
            ImageRegion {
                bytes: span(0x200, 8),
                exceptions: &[span(0x200, 4)],
            },
            ImageRegion {
                bytes: span(0x200, 4),
                exceptions: &[span(0x200, 2), span(0x202, 2)],
            },
        ];
        let check = |n| {
            Image::<Arm7TdmiArm>::new(&code)
                .with_regions(&regions[..n])
                .prepare()
                .unwrap()
                .verify_guarded(IRQ, &[r(0), r(1)], &[(r(1), 0x200)], &ALL)
        };
        check(1).unwrap();
        assert!(matches!(
            check(2),
            Err(ImageError::Write {
                input: 0,
                operand: 1,
                part: ImagePart::Region(1),
                address: 0x200
            })
        ));
    }

    #[test]
    fn a_following_store_uses_all_and_only_its_executing_bases() {
        // CMP r0,#0 / ADDNE r1,r1,#4 / STREQ or STR r2,[r1]
        let regs = [r(0), r(1)];
        let inputs = [(r(1), 0x200)];
        let code = |store| {
            [
                (0x100, op(0xe350_0000)),
                (0x104, op(0x1281_1004)),
                (0x108, op(store)),
            ]
        };
        let restricted = Policy {
            writable: &[span(0x200, 4)],
            ..Policy::default()
        };
        let eq = code(0x0581_2000);
        let prepared = Image::<Arm7TdmiArm>::new(&eq).prepare().unwrap();
        prepared
            .verify_guarded(IRQ, &regs, &inputs, &restricted)
            .unwrap();
        let always = code(0xe581_2000);
        let prepared = Image::<Arm7TdmiArm>::new(&always).prepare().unwrap();
        for protected in [0x200, 0x204] {
            let policy = Policy {
                protected: &[span(protected + 3, 1)],
                ..ALL
            };
            assert!(matches!(
                prepared.verify_guarded(IRQ, &regs, &inputs, &policy),
                Err(ImageError::Memory(Violation::Operand {
                    input: 2, operand: 0, reason: Reason::Protected { address, .. }, ..
                })) if address == protected + 3
            ));
            // Make just this alternative alias the final instruction.
            let map = [
                window(0x100, 12, 0),
                window(0x200, 4, if protected == 0x200 { 8 } else { 12 }),
                window(0x204, 4, if protected == 0x204 { 8 } else { 12 }),
            ];
            let mapped = prepared.map_storage(&map, &ALL).unwrap();
            assert!(matches!(
                mapped.verify_guarded(IRQ, &regs, &inputs),
                Err(MappedError::Alias { input: 2, operand: 0, address, alias: 0x108, .. })
                    if address == protected
            ));
        }
    }

    #[test]
    fn a_declared_literal_can_supply_a_conditional_destination() {
        // LDR r1,[pc,#0xb8] / CMP r0,#0 / STRNE r2,[r1]
        let code = [
            (0x100, op(0xe59f_10b8)),
            (0x104, op(0xe350_0000)),
            (0x108, op(0x1581_2000)),
        ];
        let literals = [(0x1c0, 0x200_u32.to_le_bytes())];
        let prepared = Image::<Arm7TdmiArm>::new(&code)
            .with_literals(&literals)
            .prepare()
            .unwrap();
        let policy = Policy {
            readable: &[span(0x1c0, 4)],
            writable: &[span(0x200, 4)],
            protected: &[],
        };
        let checked = prepared
            .verify_guarded(IRQ, &[r(0), r(1)], &[], &policy)
            .unwrap();
        assert_eq!(checked.guarded().values_before(2, &r(1)), Some(vec![0x200]));
    }
}

#[cfg(feature = "sh2-core")]
#[test]
fn a_mandatory_slot_can_write_the_skipped_fallthrough() {
    use sh2::{Location, Register, Sh2};
    // SETT / BT/S 8 / MOV.B r0,@r1 / MOV.L r0,@r2 / NOP
    // With r1=6, the slot overwrites one byte of the fallthrough.
    // With r1=0x200 it is safe. No path executes the unknown r2 store.
    let code = [
        (0, 0x0018_u16),
        (2, 0x8d01),
        (4, 0x2100),
        (6, 0x2202),
        (8, 0x0009),
    ]
    .map(|(pc, w)| (pc, sh2::decode_bytes(&w.to_be_bytes()).unwrap()));
    let regs = [
        Location::Register(Register::R1),
        Location::Register(Register::R2),
    ];
    let prepared = Image::<Sh2>::new(&code).prepare().unwrap();
    let policy = Policy {
        writable: &[span(0, 0x201)],
        ..Policy::default()
    };
    let check = |at| prepared.verify_guarded(0, &regs, &[(regs[0], at)], &policy);
    check(0x200).unwrap();
    assert!(matches!(
        check(6),
        Err(ImageError::Write {
            input: 2,
            operand: 0,
            part: ImagePart::Instruction(3),
            address: 6
        })
    ));
}
