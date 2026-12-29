// A V30 store in a different segment can reach the code's first byte.
// Keep segmented PCs and grant data access in 20-bit bus coordinates.
use program_analysis::{
    ByteSpan,
    alignment::Error,
    memory::{Image, ImageError, ImagePart, Policy, Reason, Violation},
};
use v30::{
    AnalysisPoint, CodeLocation, InterruptState,
    Location::{Register16, SegmentRegister},
    Register16 as W,
    SegmentRegister::DS,
    V30, decode_bytes,
};

fn main() {
    // MOV DS,BX / MOV [DI],AX. The image starts at 1000:0020.
    let code = [(0x20, [0x8e, 0xdb]), (0x22, [0x89, 0x05])].map(|(off, bytes)| {
        (
            CodeLocation { seg: 0x1000, off },
            decode_bytes(&bytes).unwrap().instruction,
        )
    });
    let image = Image::<V30>::new(&code).prepare().unwrap();
    let entry = AnalysisPoint::new(code[0].0, InterruptState::Enabled);
    let regs = [Register16(W::BX), SegmentRegister(DS), Register16(W::DI)];
    let policy = Policy {
        writable: &[ByteSpan::new(0x10010, 0x20).unwrap()],
        ..Default::default()
    };
    let check = |di| {
        image.verify(
            entry,
            &regs,
            &[(Register16(W::BX), 0x1001), (Register16(W::DI), di)],
            &policy,
        )
    };
    // 1001:000E occupies 1001E..1001F.
    let safe = check(0x0e).unwrap();
    assert_eq!(
        safe.memory_operands(1).unwrap()[0].bytes,
        Ok(ByteSpan::new(0x1001e, 2).unwrap())
    );

    // At 1001:000F, just the high byte aliases 1000:0020.
    assert!(matches!(
        check(0x0f),
        Err(ImageError::Write {
            input: 1,
            part: ImagePart::Instruction(0),
            address: 0x10020,
            ..
        })
    ));

    // Without the incoming BX there is no known segment for the store.
    assert!(matches!(
        image.verify(entry, &regs, &[(Register16(W::DI), 0x0e)], &policy),
        Err(ImageError::Memory(Violation::Operand {
            input: 1,
            reason: Reason::Address(Error::Unresolved),
            ..
        }))
    ));
}
