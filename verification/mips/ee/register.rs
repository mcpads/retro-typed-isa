//! EE Core Instruction Set Manual v6, §§7.1 and 7.2. Decode the
//! R-format selector independently of the GPR assignments. Keep sa
//! as the encoded five bits even when the execution domain is smaller.
use super::{
    Form::{self, *},
    G, O, v,
};

type Pair = (Form, O);

struct Registers {
    s: G,
    t: G,
    d: G,
    h: u8,
    f: u8,
}

pub(super) fn registers(word: u32, s: G, t: G, low: u16) -> Option<Pair> {
    let r = Registers {
        s,
        t,
        d: G::new((low / 2048) as u8).unwrap(),
        h: ((low / 64) % 32) as u8,
        f: (low % 64) as u8,
    };
    if word >> 26 == 0 {
        r.special(word)
    } else {
        r.mmi()
    }
}

impl Registers {
    fn three(&self, form: Form) -> Pair {
        (
            form,
            O::ThreeGeneral {
                destination: self.d,
                left: self.s,
                right: self.t,
            },
        )
    }
    fn two(&self, form: Form) -> Option<Pair> {
        (self.s == G::ZERO).then_some((
            form,
            O::TwoGeneral {
                destination: self.d,
                source: self.t,
            },
        ))
    }
    fn from(&self, form: Form) -> Option<Pair> {
        (self.s == G::ZERO && self.t == G::ZERO).then_some((
            form,
            O::GeneralDestination {
                destination: self.d,
            },
        ))
    }
    fn to(&self, form: Form) -> Option<Pair> {
        (self.d == G::ZERO && self.t == G::ZERO)
            .then_some((form, O::GeneralSource { source: self.s }))
    }
    fn mul(&self, form: Form) -> Pair {
        (
            form,
            O::Multiply {
                destination: (self.d != G::ZERO).then_some(self.d),
                left: self.s,
                right: self.t,
            },
        )
    }
    fn div(&self, form: Form) -> Option<Pair> {
        (self.d == G::ZERO).then_some((
            form,
            O::GeneralPair {
                left: self.s,
                right: self.t,
            },
        ))
    }
    fn shift(&self, form: Form) -> Option<Pair> {
        (self.s == G::ZERO).then_some((
            form,
            O::ShiftImmediate {
                destination: self.d,
                source: self.t,
                amount: v::ShiftAmount::new(self.h).unwrap(),
            },
        ))
    }
    fn variable(&self, form: Form) -> Pair {
        (
            form,
            O::ShiftVariable {
                destination: self.d,
                source: self.t,
                amount: self.s,
            },
        )
    }

    fn special(&self, word: u32) -> Option<Pair> {
        let zero = G::ZERO;
        let reg_jump = |link| {
            (
                if self.f == 8 { Jr } else { Jalr },
                O::JumpRegister {
                    source: self.s,
                    link,
                },
            )
        };
        Some(match self.f {
            0 => self.shift(Sll)?,
            2 => self.shift(Srl)?,
            3 => self.shift(Sra)?,
            12 | 13 => (
                if self.f == 12 { Syscall } else { Break },
                O::System {
                    code: v::SystemCode::new(word / 64).unwrap(),
                },
            ),
            15 if word / 2048 == 0 => (
                Sync,
                O::Sync {
                    sync_type: v::SyncType::new(self.h).unwrap(),
                },
            ),
            48..=52 | 54 => {
                let form = match self.f {
                    48 => Tge,
                    49 => Tgeu,
                    50 => Tlt,
                    51 => Tltu,
                    52 => Teq,
                    54 => Tne,
                    _ => unreachable!(),
                };
                let code = v::TrapCode::new(((word / 64) % 1024) as u16).unwrap();
                (
                    form,
                    O::TrapGeneral {
                        left: self.s,
                        right: self.t,
                        code,
                    },
                )
            }
            56 => self.shift(Dsll)?,
            58 => self.shift(Dsrl)?,
            59 => self.shift(Dsra)?,
            60 => self.shift(Dsll32)?,
            62 => self.shift(Dsrl32)?,
            63 => self.shift(Dsra32)?,
            _ if self.h != 0 => return None,
            4 => self.variable(Sllv),
            6 => self.variable(Srlv),
            7 => self.variable(Srav),
            8 if self.t == zero && self.d == zero => reg_jump(None),
            9 if self.t == zero => reg_jump(Some(self.d)),
            10 => self.three(Movz),
            11 => self.three(Movn),
            16 => self.from(Mfhi)?,
            17 => self.to(Mthi)?,
            18 => self.from(Mflo)?,
            19 => self.to(Mtlo)?,
            20 => self.variable(Dsllv),
            22 => self.variable(Dsrlv),
            23 => self.variable(Dsrav),
            24 => self.mul(Mult),
            25 => self.mul(Multu),
            26 => self.div(Div)?,
            27 => self.div(Divu)?,
            32 => self.three(Add),
            33 => self.three(Addu),
            34 => self.three(Sub),
            35 => self.three(Subu),
            36 => self.three(And),
            37 => self.three(Or),
            38 => self.three(Xor),
            39 => self.three(Nor),
            40 => self.from(Mfsa)?,
            41 => self.to(Mtsa)?,
            42 => self.three(Slt),
            43 => self.three(Sltu),
            44 => self.three(Dadd),
            45 => self.three(Daddu),
            46 => self.three(Dsub),
            47 => self.three(Dsubu),
            _ => return None,
        })
    }

    fn mmi(&self) -> Option<Pair> {
        Some(match self.f {
            8 => self.mmi0()?,
            40 => self.mmi1()?,
            9 => self.mmi2()?,
            41 => self.mmi3()?,
            48 if self.h < 5 => {
                self.from([PmfhlLw, PmfhlUw, PmfhlSlw, PmfhlLh, PmfhlSh][self.h as usize])?
            }
            52 => self.shift(Psllh)?,
            54 => self.shift(Psrlh)?,
            55 => self.shift(Psrah)?,
            60 => self.shift(Psllw)?,
            62 => self.shift(Psrlw)?,
            63 => self.shift(Psraw)?,
            _ if self.h != 0 => return None,
            0 => self.mul(Madd),
            1 => self.mul(Maddu),
            4 if self.t == G::ZERO => (
                Plzcw,
                O::TwoGeneral {
                    destination: self.d,
                    source: self.s,
                },
            ),
            // §7.2.1 places MTLO1 at 010011. Its individual diagram repeats MTHI1.
            16 => self.from(Mfhi1)?,
            17 => self.to(Mthi1)?,
            18 => self.from(Mflo1)?,
            19 => self.to(Mtlo1)?,
            24 => self.mul(Mult1),
            25 => self.mul(Multu1),
            26 => self.div(Div1)?,
            27 => self.div(Divu1)?,
            32 => self.mul(Madd1),
            33 => self.mul(Maddu1),
            49 => self.to(PmthlLw)?,
            _ => return None,
        })
    }

    fn mmi0(&self) -> Option<Pair> {
        Some(self.three(match self.h {
            0 => Paddw,
            1 => Psubw,
            2 => Pcgtw,
            3 => Pmaxw,
            4 => Paddh,
            5 => Psubh,
            6 => Pcgth,
            7 => Pmaxh,
            8 => Paddb,
            9 => Psubb,
            10 => Pcgtb,
            16 => Paddsw,
            17 => Psubsw,
            18 => Pextlw,
            19 => Ppacw,
            20 => Paddsh,
            21 => Psubsh,
            22 => Pextlh,
            23 => Ppach,
            24 => Paddsb,
            25 => Psubsb,
            26 => Pextlb,
            27 => Ppacb,
            30 => return self.two(Pext5),
            31 => return self.two(Ppac5),
            _ => return None,
        }))
    }

    fn mmi1(&self) -> Option<Pair> {
        Some(self.three(match self.h {
            1 => return self.two(Pabsw),
            2 => Pceqw,
            3 => Pminw,
            4 => Padsbh,
            5 => return self.two(Pabsh),
            6 => Pceqh,
            7 => Pminh,
            10 => Pceqb,
            16 => Padduw,
            17 => Psubuw,
            18 => Pextuw,
            20 => Padduh,
            21 => Psubuh,
            22 => Pextuh,
            24 => Paddub,
            25 => Psubub,
            26 => Pextub,
            27 => Qfsrv,
            _ => return None,
        }))
    }

    fn mmi2(&self) -> Option<Pair> {
        Some(self.three(match self.h {
            0 => Pmaddw,
            2 => return Some(self.variable(Psllvw)),
            3 => return Some(self.variable(Psrlvw)),
            4 => Pmsubw,
            8 => return self.from(Pmfhi),
            9 => return self.from(Pmflo),
            10 => Pinth,
            12 => Pmultw,
            13 => return self.div(Pdivw),
            14 => Pcpyld,
            16 => Pmaddh,
            17 => Phmadh,
            18 => Pand,
            19 => Pxor,
            20 => Pmsubh,
            21 => Phmsbh,
            26 => return self.two(Pexeh),
            27 => return self.two(Prevh),
            28 => Pmulth,
            29 => return self.div(Pdivbw),
            30 => return self.two(Pexew),
            31 => return self.two(Prot3w),
            _ => return None,
        }))
    }

    fn mmi3(&self) -> Option<Pair> {
        Some(self.three(match self.h {
            0 => Pmadduw,
            3 => return Some(self.variable(Psravw)),
            8 => return self.to(Pmthi),
            9 => return self.to(Pmtlo),
            10 => Pinteh,
            12 => Pmultuw,
            13 => return self.div(Pdivuw),
            14 => Pcpyud,
            18 => Por,
            19 => Pnor,
            26 => return self.two(Pexch),
            27 => return self.two(Pcpyh),
            30 => return self.two(Pexcw),
            _ => return None,
        }))
    }
}
