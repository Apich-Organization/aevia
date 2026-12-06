//! Static refinement facts (`FloatClasses`, integer bounds, tensor shapes,
//! and projected scalar predicates) tracked across Core IR blocks.

use crate::Atom;
use crate::Rhs;
use crate::Slot;
use aevia_rssn::deduction::FloatClasses;
use aevia_syntax::ast::BinOp;
use aevia_syntax::ast::UnOp;
use std::collections::BTreeMap;

/// Static integer interval `[min, max]` (inclusive, `None` = unbounded).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntRange {
    /// Lower bound, if known.
    pub min: Option<i128>,
    /// Upper bound, if known.
    pub max: Option<i128>,
}

impl IntRange {
    /// Singleton integer range `[value, value]`.
    #[must_use]
    pub const fn exact(value: i128) -> Self {
        Self {
            min: Some(value),
            max: Some(value),
        }
    }

    /// Returns `true` if `0` is provably excluded from this range.
    #[must_use]
    pub const fn is_nonzero(&self) -> bool {
        matches!(self.min, Some(m) if m > 0) || matches!(self.max, Some(m) if m < 0)
    }

    /// Joins two ranges conservatively at a control-flow merge.
    #[must_use]
    pub fn join(
        self,
        other: Self,
    ) -> Self {
        let min = match (self.min, other.min) {
            | (Some(a), Some(b)) => Some(a.min(b)),
            | _ => None,
        };
        let max = match (self.max, other.max) {
            | (Some(a), Some(b)) => Some(a.max(b)),
            | _ => None,
        };
        Self { min, max }
    }
}

/// Static knowledge attached to an IR slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotFact {
    /// Guaranteed IEEE-754 float classes.
    pub float_classes: FloatClasses,
    /// Known integer bounds.
    pub int_range: IntRange,
    /// Known boolean value, if constant.
    pub bool_value: Option<bool>,
    /// Whether the slot is statically known to be nonzero.
    pub nonzero: bool,
    /// Whether a tensor/scalar is statically known to contain only finite values.
    pub finite: bool,
}

impl Default for SlotFact {
    fn default() -> Self {
        Self {
            float_classes: FloatClasses::ANY,
            int_range: IntRange::default(),
            bool_value: None,
            nonzero: false,
            finite: false,
        }
    }
}

impl SlotFact {
    /// Intersects two facts along the same control-flow path (refinement).
    #[must_use]
    pub fn refine(
        self,
        other: Self,
    ) -> Self {
        Self {
            float_classes: self.float_classes.intersect(other.float_classes),
            int_range: IntRange {
                min: match (self.int_range.min, other.int_range.min) {
                    | (Some(a), Some(b)) => Some(a.max(b)),
                    | (a, b) => a.or(b),
                },
                max: match (self.int_range.max, other.int_range.max) {
                    | (Some(a), Some(b)) => Some(a.min(b)),
                    | (a, b) => a.or(b),
                },
            },
            bool_value: self.bool_value.or(other.bool_value),
            nonzero: self.nonzero || other.nonzero,
            finite: self.finite || other.finite,
        }
    }

    /// Joins two facts conservatively across control-flow branches.
    #[must_use]
    pub fn join(
        self,
        other: Self,
    ) -> Self {
        let int_range = self.int_range.join(other.int_range);
        Self {
            float_classes: self.float_classes.union(other.float_classes),
            int_range,
            bool_value: if self.bool_value == other.bool_value {
                self.bool_value
            } else {
                None
            },
            nonzero: (self.nonzero && other.nonzero) || int_range.is_nonzero(),
            finite: self.finite && other.finite,
        }
    }
}

/// Flow-sensitive static fact environment for Core IR slots.
#[derive(Clone, Debug, Default)]
pub struct FactEnv {
    slots: BTreeMap<Slot, SlotFact>,
    /// Facts implied when a boolean slot evaluates to `true`.
    when_true: BTreeMap<Slot, BTreeMap<Slot, SlotFact>>,
    /// Facts implied when a boolean slot evaluates to `false`.
    when_false: BTreeMap<Slot, BTreeMap<Slot, SlotFact>>,
}

impl FactEnv {
    /// Returns the fact currently known for `slot`.
    #[must_use]
    pub fn get(
        &self,
        slot: Slot,
    ) -> SlotFact {
        self.slots.get(&slot).cloned().unwrap_or_default()
    }

    /// Records a refined fact for `slot`.
    pub fn insert(
        &mut self,
        slot: Slot,
        fact: SlotFact,
    ) {
        self.slots.insert(slot, fact);
    }

    /// Refines `slot` by intersecting with `fact`.
    pub fn refine_slot(
        &mut self,
        slot: Slot,
        fact: SlotFact,
    ) {
        let current = self.get(slot);
        self.slots.insert(slot, current.refine(fact));
    }

    /// Records a boolean-edge implication for `cond_slot`.
    pub fn record_branch_edge(
        &mut self,
        cond_slot: Slot,
        target_slot: Slot,
        when_true: SlotFact,
        when_false: SlotFact,
    ) {
        self.when_true
            .entry(cond_slot)
            .or_default()
            .insert(target_slot, when_true);
        self.when_false
            .entry(cond_slot)
            .or_default()
            .insert(target_slot, when_false);
    }

    /// Returns a cloned environment refined with all facts implied by `cond == branch`.
    #[must_use]
    pub fn assume_atom(
        &self,
        cond: &Atom,
        branch: bool,
    ) -> Self {
        let mut next = self.clone();
        if let Atom::Local(slot) = cond {
            let mut f = next.get(*slot);
            f.bool_value = Some(branch);
            next.insert(*slot, f);
            let edges = if branch {
                self.when_true.get(slot)
            } else {
                self.when_false.get(slot)
            };
            if let Some(map) = edges {
                for (&target, fact) in map {
                    next.refine_slot(target, fact.clone());
                }
            }
        }
        next
    }

    /// Derives facts for `slot = rhs` and records comparison branch edges.
    pub fn transfer_rhs(
        &mut self,
        slot: Slot,
        rhs: &Rhs,
    ) {
        match rhs {
            | Rhs::Atom(Atom::Bool(b)) => {
                self.insert(
                    slot,
                    SlotFact {
                        bool_value: Some(*b),
                        ..SlotFact::default()
                    },
                );
            },
            | Rhs::Atom(Atom::Float(x)) => {
                self.insert(
                    slot,
                    SlotFact {
                        float_classes: FloatClasses::literal(*x),
                        nonzero: *x != 0.0,
                        finite: x.is_finite(),
                        ..SlotFact::default()
                    },
                );
            },
            | Rhs::Atom(Atom::Int(n)) => {
                use num_traits::ToPrimitive;
                use num_traits::Zero;
                let nonzero = !n.is_zero();
                let int_range = n.to_i128().map(IntRange::exact).unwrap_or_default();
                self.insert(
                    slot,
                    SlotFact {
                        int_range,
                        nonzero,
                        finite: true,
                        ..SlotFact::default()
                    },
                );
            },
            | Rhs::Atom(Atom::Local(src)) => {
                let fact = self.get(*src);
                self.insert(slot, fact);
            },
            | Rhs::Unary {
                op: UnOp::Not,
                operand: Atom::Local(src),
            } => {
                let mut fact = SlotFact::default();
                fact.bool_value = self.get(*src).bool_value.map(|b| !b);
                self.insert(slot, fact);
                if let Some(t) = self.when_true.get(src).cloned() {
                    self.when_false.insert(slot, t);
                }
                if let Some(f) = self.when_false.get(src).cloned() {
                    self.when_true.insert(slot, f);
                }
            },
            | Rhs::Binary {
                op: BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne,
                left: Atom::Local(lhs),
                right,
            } => {
                let rhs_val = match right {
                    | Atom::Float(v) => Some(*v),
                    | Atom::Int(n) => {
                        use num_traits::ToPrimitive;
                        n.to_f64()
                    },
                    | _ => None,
                };
                if let Some(v) = rhs_val {
                    if v == 0.0 {
                        let (t_nonzero, f_nonzero) = match rhs {
                            | Rhs::Binary {
                                op: BinOp::Gt | BinOp::Lt | BinOp::Ne,
                                ..
                            } => (true, false),
                            | Rhs::Binary { op: BinOp::Eq, .. } => (false, true),
                            | _ => (false, false),
                        };
                        let t_fact = SlotFact {
                            nonzero: t_nonzero,
                            finite: true,
                            ..SlotFact::default()
                        };
                        let f_fact = SlotFact {
                            nonzero: f_nonzero,
                            ..SlotFact::default()
                        };
                        self.record_branch_edge(slot, *lhs, t_fact, f_fact);
                    }
                }
                self.insert(slot, SlotFact::default());
            },
            | _ => {
                self.insert(slot, SlotFact::default());
            },
        }
    }

    /// Joins two `FactEnv`s at a control-flow merge point.
    #[must_use]
    pub fn join(
        &self,
        other: &Self,
    ) -> Self {
        let mut slots = BTreeMap::new();
        for (&slot, left) in &self.slots {
            if let Some(right) = other.slots.get(&slot) {
                slots.insert(slot, left.clone().join(right.clone()));
            }
        }
        Self {
            slots,
            when_true: BTreeMap::new(),
            when_false: BTreeMap::new(),
        }
    }
}

/// Summary of verified preconditions and postconditions for a lowered function.
#[derive(Clone, Debug, Default)]
pub struct FunctionSummary {
    /// Whether the function body is statically known to return a finite value.
    pub returns_finite: bool,
    /// Whether the function body is statically known to return a nonzero value.
    pub returns_nonzero: bool,
}
