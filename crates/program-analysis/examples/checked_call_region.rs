// Check a read after a direct SH-4 call, without treating the surrounding
// interrupt routine as a subroutine. The caller owns the immutable word at
// 0x40 and the aligned, disjoint stack. Neither body writes memory.
use program_analysis::{
    alignment::{self, Error::Misaligned},
    calls::{Contract, Function, Region, verify_sh4_region},
};
use sh4::{
    AnalysisPoint, FloatBank, FpscrState, FpuPrecision, FpuTransferSize, GeneralRegisterBank,
    GeneralRegisterLocation, Instruction as I, Location, Register as R, Sh4Pr0Sz0,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fpscr = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
    let leaf = [(0x20, I::Rts), (0x22, I::Nop)];
    let preserves = [Location::General(GeneralRegisterLocation::Primary(R::R12))];
    let update = Function::new(
        0x20,
        &leaf,
        Contract {
            preserves: &preserves,
            ..Default::default()
        },
    );
    let load = I::MovLLoad {
        rm: R::R12,
        rn: R::R0,
    };
    let code = [
        (
            0,
            I::MovLPcRel {
                rn: R::R12,
                disp: 15,
            },
        ),
        (2, I::Bsr { disp: 13 }),
        (4, I::AddImm { rn: R::R12, imm: 4 }),
        (6, load),
    ];
    let region = Region {
        entry: 0,
        code: &code,
        continuation: 8,
    };
    let point = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
        6,
        GeneralRegisterBank::Primary,
        FloatBank::Primary,
    );
    for address in [0x1000u32, 0x1002] {
        let pool = [(0x40, address.to_le_bytes())];
        let proof = verify_sh4_region(
            region,
            std::slice::from_ref(&update),
            fpscr,
            4,
            &pool,
            |_| false,
        )?;
        let reads = proof.operands(6).ok_or("missing load")?;
        let access = alignment::verify_sh4::<Sh4Pr0Sz0>(&load, point, |l| reads.get(&l).constant());
        if address == 0x1000 {
            assert_eq!(access?[0].bytes.first(), 0x1004);
        } else {
            assert_eq!(
                access.unwrap_err(),
                Misaligned {
                    address: 0x1006,
                    alignment: 4
                }
            );
        }
    }
    Ok(())
}
