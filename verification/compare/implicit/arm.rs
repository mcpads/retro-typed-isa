use super::{Rows, project};
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, Arm7TdmiThumb, ControlBit, Flag, Location as L, ProcessorMode as M,
    Register, RegisterBank as B, RegisterLocation as R, StatusLocation as S,
};
use arm946e_s::{Arm946EsArm, Arm946EsThumb};
use typed_isa_core::StaticSemantics;

pub(super) fn compare(rows: &mut Rows) {
    let modes = [
        (0x10, M::User),
        (0x11, M::Fiq),
        (0x12, M::Irq),
        (0x13, M::Supervisor),
        (0x17, M::Abort),
        (0x1b, M::Undefined),
        (0x1f, M::System),
    ];
    for version in [4, 5] {
        for (mode, entry) in modes {
            let mut check = |bits, word: u32| {
                let a = AnalysisPoint::arm(0x4000, entry);
                let t = AnalysisPoint::thumb(0x4000, entry);
                let bytes = word.to_le_bytes();
                let f = match (version, bits) {
                    (4, 32) => Arm7TdmiArm::decode_with_semantics(&bytes, &a).unwrap().1,
                    (4, 16) => {
                        Arm7TdmiThumb::decode_with_semantics(&bytes[..2], &t)
                            .unwrap()
                            .1
                    }
                    (5, 32) => Arm946EsArm::decode_with_semantics(&bytes, &a).unwrap().1,
                    (5, 16) => {
                        Arm946EsThumb::decode_with_semantics(&bytes[..2], &t)
                            .unwrap()
                            .1
                    }
                    _ => unreachable!(),
                };
                rows.check(
                    "arm-state",
                    &[version, mode, bits, word],
                    project(&f.location_accesses, role),
                );
            };
            check(32, 0xef00_0037);
            check(32, 0x1f00_0037);
            check(16, 0xdf37);
            check(32, 0xee11_ff10);
            check(32, 0xee11_1f10);
            check(32, 0x1e11_ff10);
            check(32, 0xe12f_ff12);
            check(32, 0x1592_f004);
            check(16, 0xbd01);
            if version == 5 {
                check(32, 0xe121_2374);
                check(16, 0xbe37);
                check(32, 0xe102_0051);
                check(32, 0x1102_0051);
            }
        }
    }
}

fn role(l: &L) -> Option<u32> {
    Some(match l {
        L::Status(S::Current) => 0,
        L::Status(S::Saved(M::Supervisor)) => 1,
        L::Register(R::Banked {
            register: Register::LINK,
            bank: B::Supervisor,
        }) => 2,
        L::Status(S::Saved(M::Abort)) => 3,
        L::Register(R::Banked {
            register: Register::LINK,
            bank: B::Abort,
        }) => 4,
        L::Status(_)
        | L::Register(R::Banked {
            register: Register::LINK,
            ..
        }) => panic!("unexpected bank {l:?}"),
        L::Flag(Flag::Negative) => 5,
        L::Flag(Flag::Zero) => 6,
        L::Flag(Flag::Carry) => 7,
        L::Flag(Flag::Overflow) => 8,
        L::Flag(Flag::Saturation) => 9,
        L::ControlBit(ControlBit::ThumbState) => 10,
        _ => return None,
    })
}
