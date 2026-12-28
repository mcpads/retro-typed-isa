//! A queued node always reads the latest incoming value. Popping first
//! permits an immediate requeue when processing a self-edge.
use std::collections::VecDeque;

pub(super) struct Work<T> {
    incoming: Vec<Option<T>>,
    pending: VecDeque<usize>,
    queued: Vec<bool>,
}

impl<T: Clone + Eq> Work<T> {
    pub(super) fn new(len: usize, initial: T) -> Self {
        let mut incoming = vec![None; len];
        incoming[0] = Some(initial);
        let mut queued = vec![false; len];
        queued[0] = true;
        Self {
            incoming,
            pending: VecDeque::from([0]),
            queued,
        }
    }

    pub(super) fn pop(&mut self) -> Option<(usize, T)> {
        let node = self.pending.pop_front()?;
        self.queued[node] = false;
        Some((node, self.incoming[node].clone().expect("reachable input")))
    }

    // A refined edge from a sole predecessor covers its own earlier
    // transfers. Entry also receives the initial state, even on a loop.
    pub(super) fn offer(
        &mut self,
        dst: usize,
        edge: T,
        refined: bool,
        predecessors: usize,
        join: &impl Fn(&T, &T) -> Option<T>,
    ) -> Result<(), ()> {
        let merged = match &self.incoming[dst] {
            None => edge,
            Some(old) if *old == edge => return Ok(()),
            Some(_) if refined && dst != 0 && predecessors == 1 => edge,
            Some(old) => {
                let value = join(old, &edge).ok_or(())?;
                if value == *old {
                    return Ok(());
                }
                value
            }
        };
        self.incoming[dst] = Some(merged);
        if !self.queued[dst] {
            self.queued[dst] = true;
            self.pending.push_back(dst);
        }
        Ok(())
    }
}

// Reachability from approved exits in the reversed graph.
pub(super) fn mark_returns(
    predecessors: &[Vec<usize>],
    reaches_exit: &mut [bool],
    mut exits: Vec<usize>,
) {
    while let Some(node) = exits.pop() {
        for &pred in &predecessors[node] {
            if !std::mem::replace(&mut reaches_exit[pred], true) {
                exits.push(pred);
            }
        }
    }
}

#[cfg(kani)]
mod proofs;
