//! Control-flow evidence for native floating-point specialization.

use aevia_rssn::deduction::FloatClasses;
use aevia_rssn::jit::lir::Reg;

use crate::fxhash::FxHashMap;

/// Missing registers may belong to any class. An absent path means that
/// the checked transfers established it is unreachable.
#[derive(Clone, Debug, Default)]
pub(super) struct PathFacts(FxHashMap<Reg, FloatClasses>);

impl PathFacts {
    pub(super) fn with_classes(
        register: Reg,
        classes: FloatClasses,
    ) -> Option<Self> {
        if classes.is_empty() {
            return None;
        }
        let mut path = Self::default();
        if classes != FloatClasses::ANY {
            path.0.insert(register, classes);
        }
        Some(path)
    }

    pub(super) fn classes(
        &self,
        register: Reg,
    ) -> FloatClasses {
        self.0.get(&register).copied().unwrap_or(FloatClasses::ANY)
    }

    pub(super) fn along(
        parent: Option<&Self>,
        edge: Option<&Self>,
    ) -> Option<Self> {
        let mut result = parent?.clone();
        for (&register, &classes) in &edge?.0 {
            let classes = result.classes(register).intersect(classes);
            if classes.is_empty() {
                return None;
            }
            result.0.insert(register, classes);
        }
        Some(result)
    }

    fn join(
        left: Option<&Self>,
        right: Option<&Self>,
    ) -> Option<Self> {
        match (left, right) {
            | (None, path) | (path, None) => path.cloned(),
            | (Some(left), Some(right)) => {
                let common = left
                    .0
                    .iter()
                    .filter_map(|(&register, &left_classes)| {
                        let classes = left_classes.union(right.classes(register));
                        (classes != FloatClasses::ANY).then_some((register, classes))
                    })
                    .collect();
                Some(Self(common))
            },
        }
    }
}

/// Facts holding when a Boolean register takes each value.
#[derive(Clone, Debug)]
pub(super) struct BoolEvidence {
    pub(super) when_true: Option<PathFacts>,
    pub(super) when_false: Option<PathFacts>,
}

impl Default for BoolEvidence {
    fn default() -> Self {
        Self {
            when_true: Some(PathFacts::default()),
            when_false: Some(PathFacts::default()),
        }
    }
}

impl BoolEvidence {
    pub(super) fn constant(value: bool) -> Self {
        Self {
            when_true: value.then(PathFacts::default),
            when_false: (!value).then(PathFacts::default),
        }
    }

    pub(super) const fn on(
        &self,
        value: bool,
    ) -> Option<&PathFacts> {
        if value {
            self.when_true.as_ref()
        } else {
            self.when_false.as_ref()
        }
    }

    pub(super) fn negate(self) -> Self {
        Self {
            when_true: self.when_false,
            when_false: self.when_true,
        }
    }

    pub(super) fn under(
        &self,
        path: Option<&PathFacts>,
    ) -> Self {
        Self {
            when_true: PathFacts::along(path, self.on(true)),
            when_false: PathFacts::along(path, self.on(false)),
        }
    }

    pub(super) fn join(
        &self,
        alternative: &Self,
    ) -> Self {
        Self {
            when_true: PathFacts::join(self.on(true), alternative.on(true)),
            when_false: PathFacts::join(self.on(false), alternative.on(false)),
        }
    }
}
