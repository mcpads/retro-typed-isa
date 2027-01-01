//! R30xx Appendix A and MIPS32 Vol. II. The reference uses widened
//! arithmetic and explicit modular distance at the 32-bit seam.
use allegrex::{EqualityCondition, GeneralRegister as R, Instruction as Psp};
use psx_r3000a::{Instruction as Ps1, Register as P};

const SPACE: i64 = 1 << 32;
const REGION: u64 = 1 << 28;

fn beq(target: u32) -> (Ps1, Psp) {
    let a = Ps1::Beq {
        rs: P::A0,
        rt: P::T0,
        target,
    };
    let b = Psp::EqualityBranch {
        condition: EqualityCondition::Equal,
        likely: false,
        left: R::A0,
        right: R::T0,
        target,
    };
    (a, b)
}

fn jump(target: u32, link: bool) -> (Ps1, Psp) {
    let a = if link {
        Ps1::Jal { target }
    } else {
        Ps1::J { target }
    };
    (a, Psp::Jump { link, target })
}

fn roundtrip(pc: u32, raw: u32, (a, b): (Ps1, Psp)) {
    assert_eq!(psx_r3000a::decode_word(raw, pc).unwrap(), a);
    assert_eq!(psx_r3000a::encode_word(&a, pc).unwrap(), raw);
    assert_eq!(allegrex::decode_word(raw, pc).unwrap(), b);
    assert_eq!(allegrex::encode_word(&b, pc).unwrap(), raw);
}

fn fields() -> (u32, u32, u32, u8, u8, bool) {
    let pc = kani::any::<u32>() & !3;
    let raw = u32::from(kani::any::<u16>());
    let sum = i64::from(pc) + 4 + super::signed(raw, 16) * 4;
    let target = sum.rem_euclid(SPACE) as u32;
    let s = kani::any::<u8>() & 31;
    let t = kani::any::<u8>() & 31;
    let equal: bool = kani::any();
    let word = (if equal { 0x1000_0000 } else { 0x1400_0000 })
        | (u32::from(s) << 21)
        | (u32::from(t) << 16)
        | raw;
    (pc, word, target, s, t, equal)
}

#[kani::proof]
#[kani::unwind(4)]
fn ps1_branch16() {
    let (pc, word, target, s, t, equal) = fields();
    let rs = P::new(s).unwrap();
    let rt = P::new(t).unwrap();
    let ps1 = if equal {
        Ps1::Beq { rs, rt, target }
    } else {
        Ps1::Bne { rs, rt, target }
    };
    assert_eq!(psx_r3000a::decode_word(word, pc).unwrap(), ps1);
    assert_eq!(psx_r3000a::encode_word(&ps1, pc).unwrap(), word);
}

#[kani::proof]
#[kani::unwind(4)]
fn psp_branch16() {
    let (pc, word, target, s, t, equal) = fields();
    let likely: bool = kani::any();
    let psp = Psp::EqualityBranch {
        condition: if equal {
            EqualityCondition::Equal
        } else {
            EqualityCondition::NotEqual
        },
        likely,
        left: R::new(s).unwrap(),
        right: R::new(t).unwrap(),
        target,
    };
    let word = word | (u32::from(likely) << 30);
    assert_eq!(allegrex::decode_word(word, pc).unwrap(), psp);
    assert_eq!(allegrex::encode_word(&psp, pc).unwrap(), word);
}

#[kani::proof]
#[kani::unwind(4)]
fn jump26() {
    let pc = kani::any::<u32>() & !3;
    let raw = kani::any::<u32>() & 0x03ff_ffff;
    let link: bool = kani::any();
    let region = ((u64::from(pc) + 4) / REGION) % 16;
    let target = (region * REGION + u64::from(raw) * 4) as u32;
    let word = (if link { 3 } else { 2 }) << 26 | raw;
    roundtrip(pc, word, jump(target, link));
}

#[kani::proof]
fn lowering() {
    let pc = kani::any::<u32>() & !3;
    let target: u32 = kani::any();
    let delta = i64::from(target) - i64::from(pc) - 4;
    let fits = |d| (-131_072..=131_068).contains(&d);
    let reachable = target % 4 == 0 && (fits(delta) || fits(delta + SPACE) || fits(delta - SPACE));
    let (a, b) = beq(target);
    assert_eq!(psx_r3000a::encode_word(&a, pc).is_ok(), reachable);
    assert_eq!(allegrex::encode_word(&b, pc).is_ok(), reachable);

    let reachable =
        target % 4 == 0 && u64::from(target) / REGION == (u64::from(pc) + 4) / REGION % 16;
    let (a, b) = jump(target, kani::any());
    assert_eq!(psx_r3000a::encode_word(&a, pc).is_ok(), reachable);
    assert_eq!(allegrex::encode_word(&b, pc).is_ok(), reachable);
}

// PSX-SPX COP0 exception handling. The low 11 bits are fixed. An
// inert high selector is encodable even though MFC0 cannot change rt.
#[kani::proof]
#[kani::unwind(5)]
fn ps1_cop0_selectors() {
    let n = kani::any::<u8>() & 31;
    let rt = P::new(n).unwrap();
    let rd = kani::any::<u8>() & 31;
    let write: bool = kani::any();
    let typed = if write {
        Ps1::Mtc0 { rt, rd }
    } else {
        Ps1::Mfc0 { rt, rd }
    };
    let bytes = [0, rd * 8, n + if write { 128 } else { 0 }, 0x40];
    let word = u32::from_le_bytes(bytes);
    let encoded = psx_r3000a::encode_word(&typed, 0);
    let decoded = psx_r3000a::decode_word(word, 0);
    if matches!(rd,3|5..=9|11..=31) {
        assert_eq!(encoded.unwrap(), word);
        assert_eq!(decoded.unwrap(), typed);
    } else {
        assert!(encoded.is_err());
        assert!(decoded.is_err());
    }
    let unused = (kani::any::<u32>() & 2047).max(1);
    assert!(psx_r3000a::decode_word(word + unused, 0).is_err());
}

fn check_trap_registers(op: Ps1, pc: u32) {
    use psx_r3000a::{Location, PsxR3000A};
    use typed_isa_core::{
        AccessKind::{Read, Write},
        AccessOccurrence::{Always, Conditional},
        StaticSemantics,
    };
    let f = PsxR3000A::semantics(&op, &pc).unwrap();
    let mut seen = [0u8; 4];
    for a in &f.location_accesses {
        if let Location::Cop0(r) = a.location {
            match (r.index(), a.kind, a.occurrence) {
                (13, Read, Always) => seen[0] += 1,
                (13, Write, Always) => seen[1] += 1,
                (6, Write, Conditional) => seen[2] += 1,
                (14, Write, Always) => seen[3] += 1,
                _ => panic!("unexpected exception register access"),
            }
        }
    }
    assert_eq!(seen, [1, 1, 1, 1]);
}

// PSX-SPX, CAUSE.Sw and TAR. A diagnostic code cannot turn a
// synchronous trap into a full overwrite of either register.
#[kani::proof]
#[kani::unwind(9)]
fn ps1_trap_inputs() {
    let pc = kani::any::<u32>() & !3;
    let code = kani::any::<u32>() & 0x000f_ffff;
    check_trap_registers(Ps1::Syscall { code }, pc);
    check_trap_registers(Ps1::Break { code }, pc);
}
