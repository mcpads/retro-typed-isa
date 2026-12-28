use super::{I, Instruction, O, PowerPc750Cl, PowerPcGekko, check, p};
use typed_isa_core::TypedIsa;

// Both manuals, tables 12-9, 12-10, 12-12 and 12-13. Apply the
// time-base and user monitor access rules (§2.1 and ch. 11) as well.
// USDA/SDA accept compatibility writes only. TDCL/TDCH are read-only.
const REGISTERS: [Option<p::SpecialPurposeRegister>; 1024] = {
    use p::SpecialPurposeRegister::*;
    let registers = [
        (1, Xer),
        (8, Link),
        (9, Count),
        (18, DataStorageInterruptStatus),
        (19, DataAddress),
        (22, Decrementer),
        (25, StorageDescription),
        (26, SaveRestore0),
        (27, SaveRestore1),
        (268, TimeBaseLowerRead),
        (269, TimeBaseUpperRead),
        (272, General0),
        (273, General1),
        (274, General2),
        (275, General3),
        (282, ExternalAccess),
        (284, TimeBaseLowerWrite),
        (285, TimeBaseUpperWrite),
        (287, ProcessorVersion),
        (528, InstructionBat0Upper),
        (529, InstructionBat0Lower),
        (530, InstructionBat1Upper),
        (531, InstructionBat1Lower),
        (532, InstructionBat2Upper),
        (533, InstructionBat2Lower),
        (534, InstructionBat3Upper),
        (535, InstructionBat3Lower),
        (536, DataBat0Upper),
        (537, DataBat0Lower),
        (538, DataBat1Upper),
        (539, DataBat1Lower),
        (540, DataBat2Upper),
        (541, DataBat2Lower),
        (542, DataBat3Upper),
        (543, DataBat3Lower),
        (560, InstructionBat4Upper),
        (561, InstructionBat4Lower),
        (562, InstructionBat5Upper),
        (563, InstructionBat5Lower),
        (564, InstructionBat6Upper),
        (565, InstructionBat6Lower),
        (566, InstructionBat7Upper),
        (567, InstructionBat7Lower),
        (568, DataBat4Upper),
        (569, DataBat4Lower),
        (570, DataBat5Upper),
        (571, DataBat5Lower),
        (572, DataBat6Upper),
        (573, DataBat6Lower),
        (574, DataBat7Upper),
        (575, DataBat7Lower),
        (912, GraphicsQuantization0),
        (913, GraphicsQuantization1),
        (914, GraphicsQuantization2),
        (915, GraphicsQuantization3),
        (916, GraphicsQuantization4),
        (917, GraphicsQuantization5),
        (918, GraphicsQuantization6),
        (919, GraphicsQuantization7),
        (920, HardwareImplementation2),
        (921, WritePipeAddress),
        (922, DmaUpper),
        (923, DmaLower),
        (936, UserMonitorModeControl0),
        (937, UserPerformanceMonitorCounter1),
        (938, UserPerformanceMonitorCounter2),
        (939, UserSampledInstructionAddress),
        (940, UserMonitorModeControl1),
        (941, UserPerformanceMonitorCounter3),
        (942, UserPerformanceMonitorCounter4),
        (943, UserSampledDataAddress),
        (952, MonitorModeControl0),
        (953, PerformanceMonitorCounter1),
        (954, PerformanceMonitorCounter2),
        (955, SampledInstructionAddress),
        (956, MonitorModeControl1),
        (957, PerformanceMonitorCounter3),
        (958, PerformanceMonitorCounter4),
        (959, SampledDataAddress),
        (1008, HardwareImplementation0),
        (1009, HardwareImplementation1),
        (1010, InstructionAddressBreakpoint),
        (1011, HardwareImplementation4),
        (1012, ThermalDataCacheLower),
        (1013, DataAddressBreakpoint),
        (1017, L2CacheControl),
        (1018, ThermalDataCacheUpper),
        (1019, InstructionCacheThrottlingControl),
        (1020, ThermalManagement1),
        (1021, ThermalManagement2),
        (1022, ThermalManagement3),
    ];
    let mut by_number = [None; 1024];
    let mut i = 0;
    while i < registers.len() {
        let (n, register) = registers[i];
        assert!(by_number[n].is_none());
        by_number[n] = Some(register);
        i += 1;
    }
    by_number
};

pub(super) fn verify(d: u32, n: u32, xo: u32) {
    let fields = d << 21 | (n % 32) << 16 | (n / 32) << 11;
    let bytes = (31 << 26 | fields | xo << 1).to_be_bytes();
    let gpr = O::GeneralRegister(p::GeneralRegister::new(d as u8).unwrap());
    let spr = REGISTERS[n as usize].map(O::SpecialPurposeRegister);
    let expected = match xo {
        339 if !matches!(n, 284 | 285 | 943 | 959) => {
            spr.map(|reg| Instruction::new(I::Mfspr, [gpr, reg]).unwrap())
        }
        467 if !matches!(n, 268 | 269 | 287 | 936..=942 | 1012 | 1018) => {
            spr.map(|reg| Instruction::new(I::Mtspr, [reg, gpr]).unwrap())
        }
        371 if matches!(n, 268 | 269) => {
            let half = if n == 268 {
                p::TimeBaseRegister::Lower
            } else {
                p::TimeBaseRegister::Upper
            };
            Some(Instruction::new(I::Mftb, [gpr, O::TimeBaseRegister(half)]).unwrap())
        }
        339 | 371 | 467 => None,
        _ => unreachable!(),
    };
    if let Some(expected) = expected {
        check::<PowerPc750Cl>(0, &bytes, expected.clone());
        if matches!(n, 560..=575 | 1011 | 1012 | 1018) {
            assert!(PowerPcGekko::form(&expected).is_err(), "{expected:?}");
            assert!(PowerPcGekko::encode_one(&expected, &0).is_err());
            assert!(PowerPcGekko::decode_one(&bytes, &0).is_err());
        } else {
            check::<PowerPcGekko>(0, &bytes, expected);
        }
    } else {
        assert!(
            PowerPcGekko::decode_one(&bytes, &0).is_err(),
            "Gekko {xo} {n}"
        );
        assert!(
            PowerPc750Cl::decode_one(&bytes, &0).is_err(),
            "750CL {xo} {n}"
        );
    }
}
