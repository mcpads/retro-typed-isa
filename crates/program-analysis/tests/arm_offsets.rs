//! ARM DDI 0100I addressing modes 2 and 3, Thumb register, immediate and
//! SP-relative formats. Fixed little-endian encodings keep the expected
//! byte displacements independent of the profile's offset representation.
use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, Arm7TdmiThumb, Location, ProcessorMode, Register};
#[cfg(feature = "arm946e-s")]
use arm946e_s::{Arm946EsArm, Arm946EsThumb};
use program_analysis::{
    ByteSpan,
    alignment::{Access, Error, verify_arm_offset},
    bounds::Table,
};
use typed_isa_core::{AccessKind::*, StaticSemantics};

fn arm<P>()
where
    P: StaticSemantics<CodeLocation = u32, AnalysisPoint = AnalysisPoint, Location = Location>,
{
    let at = AnalysisPoint::arm(0x100, ProcessorMode::Fiq);
    let decode = |word: u32| {
        P::decode_one(&word.to_le_bytes(), &at.location)
            .unwrap()
            .instruction()
            .clone()
    };
    let reg = |n| at.register_location(Register::new(n).unwrap());
    // LDRB r1,[r11,r8,lsl #1]. The index and base are both banked.
    let load = decode(0xe7db_1088);
    let get = |base, index| {
        move |r| {
            if r == reg(11) {
                Some(base)
            } else if r == reg(8) {
                Some(index)
            } else {
                None
            }
        }
    };
    let table = Table::new(0x1000, 4, 2).unwrap();
    for n in 0..4 {
        let a = verify_arm_offset::<P>(&load, at, 1, get(0x1000, n)).unwrap();
        assert_eq!(a.kind, Read);
        assert_eq!(a.bytes, table.field(n..=n, 0, 1, 1).unwrap());
        table.check_access(n, a.bytes).unwrap();
        assert!(table.check_access(n ^ 1, a.bytes).is_err());
    }
    for (base, index) in [(0, 0x8000_0000), (u32::MAX - 1, 1)] {
        assert_eq!(
            verify_arm_offset::<P>(&load, at, 1, get(base, index)),
            Err(Error::Overflow)
        );
    }
    for mode in [ProcessorMode::System, ProcessorMode::Unknown] {
        assert_eq!(
            verify_arm_offset::<P>(&load, AnalysisPoint::arm(0x100, mode), 1, get(0, 1)),
            Err(Error::Unresolved)
        );
    }
    assert_eq!(
        verify_arm_offset::<P>(
            &load,
            AnalysisPoint::arm(0x100, ProcessorMode::Unknown),
            1,
            |_| Some(0)
        ),
        Err(Error::Unresolved)
    );
    assert_eq!(
        verify_arm_offset::<P>(&load, AnalysisPoint::thumb(0x100, at.mode), 1, get(0, 1)),
        Err(Error::Instruction)
    );

    // STRH r7,[sp,#50] and LDRH r1,[r0,-r2].
    let store = decode(0xe1cd_73b2);
    let sp = |r| (r == reg(13)).then_some(0);
    assert_eq!(
        verify_arm_offset::<P>(&store, at, 2, sp).unwrap(),
        Access {
            kind: Write,
            bytes: ByteSpan::new(50, 2).unwrap()
        }
    );
    assert_eq!(
        verify_arm_offset::<P>(&store, at, 4, sp),
        Err(Error::Misaligned {
            address: 50,
            alignment: 4
        })
    );
    let sub = decode(0xe110_10b2);
    assert_eq!(
        verify_arm_offset::<P>(&store, at, 1, |_| Some(1)),
        Err(Error::Misaligned {
            address: 51,
            alignment: 2
        })
    );
    assert_eq!(
        verify_arm_offset::<P>(&decode(0xe591_0000), at, 1, |_| Some(0x101)),
        Err(Error::Misaligned {
            address: 0x101,
            alignment: 4
        })
    );
    let values = |r| Some(if r == reg(0) { 8 } else { 2 });
    assert_eq!(
        verify_arm_offset::<P>(&sub, at, 2, values).unwrap().bytes,
        ByteSpan::new(6, 2).unwrap()
    );
    assert_eq!(
        verify_arm_offset::<P>(&decode(0xe500_2004), at, 4, |_| Some(3)),
        Err(Error::Overflow)
    ); // STR r2,[r0,#-4]
    assert_eq!(
        verify_arm_offset::<P>(&decode(0xe791_0f82), at, 4, |_| Some(2)),
        Err(Error::Overflow)
    ); // LSL #31

    for word in [
        0xe5b1_0004, // pre-indexed with write-back
        0xe481_0004, // post-indexed
        0x1591_0000, // predicated
        0xe791_00a2, // logical right shift
        0xe59f_0004, // PC-relative literal
        0xe102_0091, // SWP reads and writes
        0xe88d_0012, // STM
    ] {
        assert_eq!(
            verify_arm_offset::<P>(&decode(word), at, 1, |_| Some(0)),
            Err(Error::Unsupported),
            "{word:08x}"
        );
    }
}

fn thumb<P>()
where
    P: StaticSemantics<CodeLocation = u32, AnalysisPoint = AnalysisPoint, Location = Location>,
{
    let at = AnalysisPoint::thumb(0x102, ProcessorMode::System);
    let check = |word: u16, align, inputs: &[(u8, u32)]| {
        let ins = P::decode_one(&word.to_le_bytes(), &at.location).unwrap();
        verify_arm_offset::<P>(ins.instruction(), at, align, |r| {
            inputs.iter().find_map(|&(n, value)| {
                (r == at.register_location(Register::new(n).unwrap())).then_some(value)
            })
        })
    };
    // Immediate offsets have already been scaled to bytes by the profile.
    assert_eq!(
        check(0x88c8, 2, &[(1, 10)]).unwrap(),
        Access {
            kind: Read,
            bytes: ByteSpan::new(16, 2).unwrap()
        }
    );
    assert_eq!(
        check(0x9202, 4, &[(13, 0)]).unwrap(),
        Access {
            kind: Write,
            bytes: ByteSpan::new(8, 4).unwrap()
        }
    );
    assert_eq!(
        check(0x5cc2, 1, &[(0, 10), (3, 3)]).unwrap().bytes,
        ByteSpan::new(13, 1).unwrap()
    );
    assert_eq!(check(0x5cc2, 1, &[(0, 10)]), Err(Error::Unresolved));
    assert_eq!(
        check(0x9202, 1, &[(13, u32::MAX - 10)]),
        Err(Error::Overflow)
    );
    assert_eq!(check(0x88c8, 0, &[(1, 0)]), Err(Error::InvalidLayout));
    assert_eq!(
        check(0x88c8, 1, &[(1, 1)]),
        Err(Error::Misaligned {
            address: 7,
            alignment: 2
        })
    );
    assert_eq!(check(0xb502, 4, &[(13, 0)]), Err(Error::Unsupported));
    assert_eq!(check(0x2000, 1, &[]), Err(Error::NoMemory));
}

#[test]
fn scalar_offsets_on_both_arm_states() {
    arm::<Arm7TdmiArm>();
    #[cfg(feature = "arm946e-s")]
    {
        arm::<Arm946EsArm>();
        let double = arm946e_s::decode_arm_bytes(&0xe1c3_00d8_u32.to_le_bytes()).unwrap();
        assert_eq!(
            verify_arm_offset::<Arm946EsArm>(
                &double,
                AnalysisPoint::arm(0, ProcessorMode::System),
                4,
                |_| Some(0)
            ),
            Err(Error::Unsupported)
        );
    }
}

#[test]
fn scalar_offsets_on_both_thumb_states() {
    thumb::<Arm7TdmiThumb>();
    #[cfg(feature = "arm946e-s")]
    thumb::<Arm946EsThumb>();
}
