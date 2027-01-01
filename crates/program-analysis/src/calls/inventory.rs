//! Bind declarations to exact instruction owners and original body indices.
//! Validate the shared address space first. Resolve each body's routes just
//! before checking its paths so failures keep their declaration order.
use super::{
    Bounds, Callback, Error, Function, Machine, Policy, Summary, WordContract, cursor, fields,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};
use typed_isa_core::{IndirectCall, StaticSemantics};

type Failure<S> = Error<<S as StaticSemantics>::SemanticError, <S as StaticSemantics>::Location>;

pub(super) struct Site {
    pub(super) entry: u32,
    pub(super) index: usize,
}

pub(super) type Sites = BTreeMap<u32, Site>;

pub(super) struct Inventory<'a, S: Machine, A> {
    pub(super) policy: Policy<'a, S::Location, A>,
    pub(super) sites: Sites,
    pub(super) registers: Vec<S::Location>,
    pub(super) bounds: Bounds,
}

// The graph follows proposed destinations by instruction index. At the
// owner and in its slot, check the corresponding obligation by address.
#[derive(Clone, Copy)]
pub(super) enum Route<'a, L> {
    Local(u32),
    Exit(u32),
    Call(u32),
    Callback(&'a Callback<'a, L>),
}

pub(super) struct Body<'a, S: Machine> {
    pub(super) function: &'a Function<'a, S::Instruction, S::Location>,
    sites: &'a Sites,
    pub(super) routes: BTreeMap<u32, Route<'a, S::Location>>,
    pub(super) captures: BTreeMap<u32, u32>,
    pub(super) code: &'a [(u32, S::Instruction)],
    pub(super) local_jumps: Vec<(usize, S::AnalysisPoint)>,
    pub(super) indirect: Vec<(usize, IndirectCall<S::AnalysisPoint>)>,
}

impl<'a, S: Machine> Body<'a, S> {
    pub(super) fn owns(&self, pc: u32) -> bool {
        self.sites
            .get(&pc)
            .is_some_and(|s| s.entry == self.function.entry)
    }

    pub(super) fn callback(&self, pc: u32) -> Option<&'a Callback<'a, S::Location>> {
        match self.routes.get(&pc)? {
            Route::Callback(cb) => Some(cb),
            _ => None,
        }
    }
}

impl<'a, S: Machine, A> Inventory<'a, S, A> {
    pub(super) fn new(
        functions: &[Function<'a, S::Instruction, S::Location>],
        alignment: u32,
        literals: &[(u32, [u8; 4])],
        words: Option<&[u32]>,
        allow: A,
    ) -> Result<Self, Failure<S>> {
        if alignment < 4
            || !alignment.is_power_of_two()
            || functions.iter().all(|f| f.code.is_none())
        {
            return Err(Error::Configuration);
        }
        let mut entries = BTreeMap::new();
        let mut sites = Sites::default();
        let mut bounds = Bounds::default();
        let mut detours = BTreeSet::new();
        let registers = S::registers();
        let mut tracked = BTreeSet::new();
        for &w in words.unwrap_or_default() {
            if !w.is_multiple_of(4) || !tracked.insert(w) {
                return Err(Error::Inventory(w));
            }
        }
        for f in functions {
            if !f.exit_jumps.is_empty() || f.region_exit.is_some() {
                detours.insert(f.entry);
            }
            let summary = Summary {
                contract: f.contract,
                words: f.words,
            };
            if !f.entry.is_multiple_of(S::WIDTH) || entries.insert(f.entry, summary).is_some() {
                return Err(Error::Inventory(f.entry));
            }
            if !f.contract.valid::<S>(&registers, &mut bounds)
                || !cursor::Cursor::valid::<S>(f.cursors, &registers)
                || !f.words.valid::<S>(&f.contract, &registers, &tracked)
            {
                return Err(Error::Contract(f.entry));
            }
            for cb in f.callbacks {
                let effects = WordContract {
                    preserves: cb.preserves,
                    ..Default::default()
                };
                if !tracked.contains(&cb.word)
                    || !cb.contract.valid::<S>(&registers, &mut bounds)
                    || !effects.valid::<S>(&cb.contract, &registers, &tracked)
                {
                    return Err(Error::Contract(f.entry));
                }
            }
            for (index, (pc, op)) in f.code.unwrap_or_default().iter().enumerate() {
                if let Some(test) = S::comparison(op, None) {
                    bounds.limit(test.limit);
                }
                if !pc.is_multiple_of(S::WIDTH)
                    || sites
                        .insert(
                            *pc,
                            Site {
                                entry: f.entry,
                                index,
                            },
                        )
                        .is_some()
                {
                    return Err(Error::Inventory(*pc));
                }
            }
        }
        for &entry in entries.keys() {
            if sites.get(&entry).is_some_and(|owner| owner.entry != entry) {
                return Err(Error::Inventory(entry));
            }
        }
        // A tracked or immutable word cannot contain an instruction start,
        // including the second halfword on SuperH, or an external entry.
        let occupied =
            |w| (w..=(w | 3)).any(|p| sites.contains_key(&p) || entries.contains_key(&p));
        let mut pool = BTreeMap::new();
        for &w in &tracked {
            if occupied(w) {
                return Err(Error::Inventory(w));
            }
        }
        for &(at, bytes) in literals {
            if !at.is_multiple_of(4)
                || tracked.contains(&at)
                || occupied(at)
                || pool.insert(at, bytes).is_some()
            {
                return Err(Error::Inventory(at));
            }
        }
        for next in functions
            .iter()
            .filter_map(|f| f.region_exit.map(|end| *end.continuation()))
        {
            if sites.contains_key(&next)
                || entries.contains_key(&next)
                || pool.contains_key(&(next & !3))
            {
                return Err(Error::Inventory(next));
            }
        }
        let policy = Policy {
            entries,
            detours,
            literals: pool,
            words: tracked,
            stores: RefCell::default(),
            observations: (words.is_some() || functions.iter().any(|f| f.region_exit.is_some()))
                .then(RefCell::default),
            alignment,
            allow,
        };
        Ok(Self {
            policy,
            sites,
            registers,
            bounds,
        })
    }

    pub(super) fn body<'b>(
        &'b self,
        f: &'b Function<'a, S::Instruction, S::Location>,
    ) -> Result<Option<Body<'b, S>>, Failure<S>> {
        let entry = f.entry;
        let Some(code) = f.code else {
            if !f.indirect.is_empty()
                || !f.local_jumps.is_empty()
                || !f.exit_jumps.is_empty()
                || !f.callbacks.is_empty()
                || !f.captures.is_empty()
                || !f.cursors.is_empty()
                || !f.reads.is_empty()
                || f.scratch != 0
            {
                return Err(Error::Contract(entry));
            }
            #[cfg(feature = "field-routines")]
            if !f.claims.is_empty() {
                return Err(Error::Contract(entry));
            }
            return Ok(None);
        };
        // A site in another body can have the same input index. Establish
        // ownership before using the index to read this body's instruction.
        let position = |pc| {
            self.sites
                .get(&pc)
                .filter(|s| s.entry == entry)
                .map(|s| s.index)
        };
        let owns = |pc| position(pc).is_some();
        if !fields::valid::<S>(f.reads, &self.registers, owns) {
            return Err(Error::Contract(entry));
        }
        #[cfg(feature = "field-routines")]
        if !f.claims.valid_updates(f.reads, owns) {
            return Err(Error::Contract(entry));
        }
        let mut local_jumps = Vec::with_capacity(f.local_jumps.len());
        let mut routes = BTreeMap::new();
        for (edges, local) in [(f.local_jumps, true), (f.exit_jumps, false)] {
            for &(site, target) in edges {
                let index = position(site).ok_or(Error::Inventory(site))?;
                let route = if local {
                    Route::Local(target)
                } else {
                    Route::Exit(target)
                };
                if S::jump_register(&code[index].1).is_none()
                    || routes.insert(site, route).is_some()
                    || !target.is_multiple_of(S::WIDTH)
                {
                    return Err(Error::Inventory(site));
                }
                if local {
                    if !owns(target) {
                        return Err(Error::Inventory(target));
                    }
                    local_jumps.push((index, S::point(target)));
                } else if self.sites.contains_key(&target)
                    || self.policy.entries.contains_key(&target)
                    || self.policy.literals.contains_key(&(target & !3))
                    || self.policy.words.contains(&(target & !3))
                {
                    return Err(Error::Inventory(target));
                }
            }
        }
        let mut resolved = Vec::with_capacity(f.indirect.len() + f.callbacks.len());
        // Preserve the complete declaration list. The path checker is
        // responsible for duplicate and invalid linked-call diagnostics.
        for &(site, target) in f.indirect {
            let index = position(site).ok_or(Error::Inventory(site))?;
            resolved.push((index, IndirectCall::Target(S::point(target))));
            routes.insert(site, Route::Call(target));
        }
        for cb in f.callbacks {
            let index = position(cb.site).ok_or(Error::Inventory(cb.site))?;
            resolved.push((index, IndirectCall::External));
            routes.insert(cb.site, Route::Callback(cb));
        }
        let mut captures = BTreeMap::new();
        for &(site, word) in f.captures {
            let index = position(site).ok_or(Error::Contract(entry))?;
            let op = &code[index].1;
            if !self.policy.words.contains(&word)
                || captures.insert(site, word).is_some()
                || !(S::is_call(op) || S::call_register(op).is_some())
            {
                return Err(Error::Contract(entry));
            }
        }
        Ok(Some(Body {
            function: f,
            sites: &self.sites,
            routes,
            captures,
            code,
            local_jumps,
            indirect: resolved,
        }))
    }
}
