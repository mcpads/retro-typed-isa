//! ARM7TDMI BX and ARM-state LDR pc at explicit program points.
use super::Rows;
use arm7tdmi::{
    AnalysisPoint as Point, Arm7TdmiArm as Arm, Arm7TdmiThumb as Thumb, ArmAssembler,
    ArmAssemblerError, ControlFlow, ExecutionState as State, IndirectTarget, ProcessorMode,
    RegisterLocation, ThumbAssembler, ThumbAssemblerError, decode_arm_bytes, decode_thumb_bytes,
};
use typed_isa_core::{
    ControlAction, ControlTarget, LocalControlFailure as Failure, StaticSemantics, TypedIsa,
};

fn encode(target: Option<Point>, mode: ProcessorMode) -> Vec<u32> {
    let Some(p) = target else { return vec![0] };
    assert_eq!(p.mode, mode);
    let state = match p.state {
        State::Arm => 1,
        State::Thumb => 2,
        State::Unknown => panic!(),
    };
    vec![state, p.location]
}

fn operands(rows: &mut Rows) {
    use ProcessorMode::*;
    for thumb in [false, true] {
        for address in [0, 1, 2, 3, 0xffff_fffc] {
            for base in [0, 0x0800_0000, 0x8000_0000, 0xffff_fffc] {
                for v in base..=base + 3 {
                    let args = [u32::from(thumb), address, v];
                    let expected = rows.expected("arm-register", &args);
                    for mode in [
                        User, System, Fiq, Irq, Supervisor, Abort, Undefined, Unknown,
                    ] {
                        let p = if thumb {
                            Point::thumb(0, mode)
                        } else {
                            Point::arm(0, mode)
                        };
                        let mut dest = encode(p.exchange_target(v), mode);
                        dest.extend(encode(p.armv4t_ldr_pc_target(address, v), mode));
                        assert_eq!(dest, expected, "arm-register {args:?} {mode:?}");
                    }
                }
            }
        }
    }
}

fn instruction(thumb: bool, cond: u32, reg: u32, pc: u32) -> Option<ControlFlow> {
    let mode = ProcessorMode::Irq;
    if thumb {
        let bytes = (0x4700 | ((reg as u16) << 3)).to_le_bytes();
        let op = decode_thumb_bytes(&bytes).unwrap();
        let flow = Thumb::semantics(&op, &Point::thumb(pc, mode));
        assert_eq!(Thumb::decode_one(&bytes, &pc).is_ok(), flow.is_ok());
        assert_eq!(Thumb::encode_one(&op, &pc).is_ok(), flow.is_ok());
        Some(flow.ok()?.control_flow)
    } else {
        let bytes = (cond << 28 | 0x012f_ff10 | reg).to_le_bytes();
        let op = decode_arm_bytes(&bytes).unwrap();
        let flow = Arm::semantics(&op, &Point::arm(pc, mode));
        assert_eq!(Arm::decode_one(&bytes, &pc).is_ok(), flow.is_ok());
        assert_eq!(Arm::encode_one(&op, &pc).is_ok(), flow.is_ok());
        Some(flow.ok()?.control_flow)
    }
}

fn flow(thumb: bool, cond: u32, reg: u32, pc: u32) -> Vec<u32> {
    let Some(f) = instruction(thumb, cond, reg, pc) else {
        return vec![0];
    };
    assert!(f.delay_slot.is_none());
    let ControlAction::Transfer { target } = f.action else {
        panic!("{f:?}")
    };
    let mut actual = match target {
        ControlTarget::Direct(dest) => encode(Some(dest), ProcessorMode::Irq),
        ControlTarget::Indirect(IndirectTarget::ExchangeRegister(source)) => {
            let r = match source {
                RegisterLocation::Unbanked(r)
                | RegisterLocation::High { register: r, .. }
                | RegisterLocation::Banked { register: r, .. } => r,
                _ => panic!("{source:?}"),
            };
            vec![3, r.index().into()]
        }
        _ => panic!("{target:?}"),
    };
    if let Some(p) = f.fallthrough {
        assert_eq!((p.mode, p.state), (ProcessorMode::Irq, State::Arm));
        actual.push(p.location);
    }
    actual
}

fn entry(thumb: bool, cond: u32, reg: u32, layout: u32) -> u32 {
    let err = if thumb {
        let mut asm = ThumbAssembler::new();
        let branch = (0x4700 | ((reg as u16) << 3)).to_le_bytes();
        let bytes = 0x2000_u16.to_le_bytes();
        let filler = decode_thumb_bytes(&bytes).unwrap();
        asm.emit(decode_thumb_bytes(&branch).unwrap()).emit(filler);
        if layout != 3 {
            asm.label("target");
        }
        match layout {
            0 => {
                asm.emit(filler);
            }
            1 => {
                asm.data(bytes);
            }
            _ => {}
        }
        match asm.assemble(0) {
            Ok(_) => return 0,
            Err(ThumbAssemblerError::LocalControl(e)) => e,
            Err(e) => panic!("{e:?}"),
        }
    } else {
        let mut asm = ArmAssembler::new();
        let branch = (cond << 28 | 0x012f_ff10 | reg).to_le_bytes();
        let bytes = 0xe1a0_0000_u32.to_le_bytes();
        let filler = decode_arm_bytes(&bytes).unwrap();
        asm.emit(decode_arm_bytes(&branch).unwrap()).emit(filler);
        if layout != 3 {
            asm.label("target");
        }
        match layout {
            0 => {
                asm.emit(filler);
            }
            1 => {
                asm.data(bytes);
            }
            _ => {}
        }
        match asm.assemble(0) {
            Ok(_) => return 0,
            Err(ArmAssemblerError::LocalControl(e)) => e,
            Err(e) => panic!("{e:?}"),
        }
    };
    assert_eq!(err.labels, ["target"]);
    assert_eq!(err.site.target, if thumb { 4 } else { 8 });
    match err.failure {
        Failure::NotInstruction => 1,
        Failure::StateMismatch {
            arrival: State::Arm,
            required: State::Thumb,
        } => 2,
        _ => panic!("{err:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    operands(rows);
    for thumb in [false, true] {
        for cond in (if thumb { 14 } else { 0 })..=14 {
            for reg in 0..16 {
                for pc in [0, 2, 0x0800_0000, 0xffff_fff8, 0xffff_fffc, 0xffff_fffe] {
                    rows.check(
                        "arm-flow",
                        &[thumb.into(), cond, reg, pc],
                        flow(thumb, cond, reg, pc),
                    );
                }
                for layout in 0..4 {
                    rows.check(
                        "arm-entry",
                        &[thumb.into(), cond, reg, layout],
                        [entry(thumb, cond, reg, layout)],
                    );
                }
            }
        }
    }
}
