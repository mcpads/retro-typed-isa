//! Construction and admission of the outbound transfer and its return.
#[cfg(kani)]
mod proofs;
use super::*;
use typed_isa_core::{DelaySlotExecution, TypedIsa};

pub(super) struct Route<S: CallProfile> {
    pub site: Vec<S::Instruction>,
    pub continuation: usize,
    pub frame: usize,
    pub reserved: Vec<S::Location>,
    destination: S::AnalysisPoint,
    ret: Option<S::Instruction>,
    slot: Option<S::Instruction>,
}

fn size<S: TypedIsa>(i: &S::Instruction, p: &S::CodeLocation) -> Result<usize, Error> {
    S::encode_one(i, p)
        .map(|b| b.len().get())
        .map_err(|_| Error::Placement)
}

impl<S: CallProfile> Route<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    pub fn finish(&self, at: &S::AnalysisPoint) -> Result<Vec<S::Instruction>, Error> {
        let ret = match &self.ret {
            Some(i) => i.clone(),
            None => S::jump(at, &self.destination).ok_or(Error::Placement)?,
        };
        let facts = S::semantics(&ret, at).map_err(|_| Error::Placement)?;
        let flow = facts.control_flow;
        let valid = match (&self.ret, flow.action) {
            (
                None,
                ControlAction::Transfer {
                    target: ControlTarget::Direct(p),
                },
            ) => p == self.destination,
            (Some(_), ControlAction::Return { .. }) => true,
            // JR $ra only has this role inside the paired, checked call.
            (
                Some(_),
                ControlAction::Transfer {
                    target: ControlTarget::Indirect(t),
                },
            ) => S::link_jump(&t),
            _ => false,
        };
        let len = size::<S>(&ret, &at.code_location())?;
        if !valid
            || flow.fallthrough.is_some()
            || !slot_matches::<S>(at, len, &flow.delay_slot, self.slot.is_some())
        {
            return Err(Error::Placement);
        }
        Ok(std::iter::once(ret).chain(self.slot.clone()).collect())
    }
}

// Fill only with complete instructions. The return may precede padding.
fn padding(extent: usize, used: usize, width: usize) -> Option<usize> {
    let space = extent.checked_sub(used)?;
    (width != 0 && space.is_multiple_of(width)).then(|| space / width)
}

fn slot_matches<S: CallProfile>(
    start: &S::AnalysisPoint,
    len: usize,
    actual: &Option<typed_isa_core::DelaySlot<S::AnalysisPoint>>,
    delayed: bool,
) -> bool {
    match actual {
        Some(slot) => {
            delayed
                && slot.execution == DelaySlotExecution::Always
                && S::advance(start, len).as_ref() == Some(&slot.point)
        }
        None => !delayed,
    }
}

impl<S: CallProfile> Hook<'_, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    pub(super) fn route(&self, options: &Options<'_, S>) -> Result<Route<S>, Error> {
        let mut site = Vec::new();
        let mut reserved = Vec::new();
        let mut restore = None;
        let register = S::link_register();
        let delayed = register.is_some();
        let mut branch = false;
        match (&options.link, register) {
            (LinkMode::Default, None) => {}
            (LinkMode::Default, Some(_)) => branch = true,
            (LinkMode::Clobber, Some(link)) if self.outputs.contains(&link) => reserved.push(link),
            (LinkMode::SaveIn(r), Some(link)) if self.outputs.contains(r) => {
                let (save, reload) = S::save_link(r).ok_or(Error::Link)?;
                reserved.push(link);
                reserved.push((*r).clone());
                site.push(save);
                restore = Some(reload);
            }
            _ => return Err(Error::Link),
        }
        let mut offset = site
            .first()
            .map(|i| Self::size(i, &self.entry))
            .transpose()?
            .unwrap_or_default();
        let point = |n| S::advance(&self.entry, n).ok_or(Error::Placement);
        let via = if let Some(r) = options.target_register {
            if !delayed || branch || !self.outputs.contains(r) || reserved.contains(r) {
                return Err(Error::Link);
            }
            let mut setup = S::call_via(&point(offset)?, &self.trampoline, r)?;
            let call = setup.pop().ok_or(Error::Link)?;
            for i in setup {
                offset += Self::size(&i, &point(offset)?)?;
                site.push(i);
            }
            reserved.push(r.clone());
            Some(call)
        } else {
            None
        };
        let at = point(offset)?;
        let Link {
            call,
            ret,
            nop,
            frame,
        } = S::link(&at, &self.trampoline).ok_or(Error::Placement)?;
        let width = Self::size(&nop, &at)?;
        if let Some(bytes) = options.preceding
            && (!delayed || bytes.len() != width)
        {
            return Err(Error::Boundary);
        }
        let transfer = if branch {
            S::jump(&at, &self.trampoline).ok_or(Error::Placement)?
        } else {
            via.unwrap_or(call)
        };
        let len = Self::size(&transfer, &at)?;
        let slot = delayed.then(|| nop.clone());
        let end = offset + len + if delayed { width } else { 0 };
        let destination = S::advance(&self.entry, end).ok_or(Error::Placement)?;
        let flow = S::semantics(&transfer, &at)
            .map_err(|_| Error::Placement)?
            .control_flow;
        let valid = match flow.action {
            ControlAction::LinkedTransfer {
                target: ControlTarget::Direct(t),
                return_site,
            } => {
                !branch
                    && options.target_register.is_none()
                    && t == self.trampoline
                    && return_site == destination
            }
            ControlAction::LinkedTransfer {
                target: ControlTarget::Indirect(t),
                return_site,
            } => {
                options
                    .target_register
                    .is_some_and(|r| S::register_target(&t).as_ref() == Some(r))
                    && return_site == destination
            }
            ControlAction::Transfer {
                target: ControlTarget::Direct(t),
            } => branch && t == self.trampoline,
            _ => false,
        };
        if !valid
            || flow.fallthrough.is_some()
            || !slot_matches::<S>(&at, len, &flow.delay_slot, delayed)
        {
            return Err(Error::Placement);
        }
        site.push(transfer);
        site.extend(slot.clone());
        let continuation = site.len();
        let mut used = end;
        if let Some(ins) = restore {
            used += Self::size(&ins, &destination)?;
            site.push(ins);
        }
        let count = padding(self.original.len(), used, width).ok_or(Error::Capacity)?;
        site.resize(site.len() + count, nop);
        Ok(Route {
            site,
            continuation,
            frame,
            reserved,
            destination,
            ret: (!branch).then_some(ret),
            slot,
        })
    }
}
