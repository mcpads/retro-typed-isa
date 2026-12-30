use i386::{
    AddressSize, AnalysisPoint, CodeLocation, CodeMode, GeneralRegister, I386Code32,
    InterruptState, Location, Register32, decode_bytes,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{
        Image, Policy, StorageWindow,
        i386::{Segment, Segments},
    },
};

fn main() {
    // MOV FS:[EBP + ECX*4 - 8],EDX. Only the address inputs are needed.
    let installed = [0x64, 0x89, 0x54, 0x8d, 0xf8];
    let instruction = decode_bytes(&installed, CodeMode::Code32)
        .unwrap()
        .into_instruction();
    let pc = CodeLocation::new(0x18, 0x100);
    let entry = AnalysisPoint::new(pc, InterruptState::Disabled, AddressSize::Bits16);
    let gpr = |r| Location::GeneralRegister(GeneralRegister::Doubleword(r));
    let bp = gpr(Register32::Ebp);
    let cx = gpr(Register32::Ecx);
    let body = [(pc, instruction)];
    let registers = [bp, cx];
    let inputs = [(bp, 0x40), (cx, 3)];
    let analysis =
        RegisterAnalysis::<I386Code32>::analyze_with_inputs(&body, entry, &registers, &inputs)
            .unwrap();

    // Known offsets alone do not identify linear addresses.
    assert_eq!(
        analysis.memory_operands(0).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
    let segment = |base| Segment {
        base,
        limit: 0xffff,
    };
    let segments = Segments {
        cs_selector: 0x18,
        stack_address_size: AddressSize::Bits16,
        cs: segment(0x10_0000),
        ds: segment(0x20_0000),
        ss: segment(0x30_0000),
        es: segment(0x40_0000),
        fs: segment(0x50_0000),
        gs: segment(0x60_0000),
    };
    let data = ByteSpan::new(0x50_0044, 4).unwrap();
    assert_eq!(segments.operands(&analysis, 0).unwrap()[0].bytes, Ok(data));
    let allowed = Policy {
        writable: &[data],
        ..Policy::default()
    };
    segments.verify_memory(&analysis, &allowed).unwrap();

    // File offsets and storage identities are independent caller inputs.
    let image = Image::<I386Code32>::new(&body)
        .prepare_i386(segments)
        .unwrap();
    image
        .check_output(&installed, |linear| {
            linear.checked_sub(0x10_0100).map(|n| n as usize)
        })
        .unwrap();
    let text = StorageWindow {
        logical: ByteSpan::new(0x10_0100, 5).unwrap(),
        space: 0,
        offset: 0,
    };
    let separate = StorageWindow {
        logical: data,
        space: 1,
        offset: 0,
    };
    let verify = |write| {
        image
            .map_storage(&[text, write], &allowed)
            .unwrap()
            .verify(entry, &registers, &inputs)
    };
    verify(separate).unwrap();
    assert!(
        verify(StorageWindow {
            space: 0,
            ..separate
        })
        .is_err()
    );

    // The first byte fits a shorter segment, but the fourth does not.
    let mut shorter = segments;
    shorter.fs.limit = 0x46;
    assert_eq!(
        shorter.operands(&analysis, 0).unwrap()[0].bytes,
        Err(Error::Overflow)
    );
    assert!(shorter.verify_memory(&analysis, &allowed).is_err());
}
