//! Native code for checked hot scalar functions and `@jit` functions.
//!
//! Pure `Float`/`Int`/`Bool` functions are lowered to RSSN's LIR (a typed
//! register machine with real branches, loops and calls) and compiled with
//! Cranelift; see the section "Native compilation through LIR" below. The
//! straight-line [`Builder`] remains for the device seam ([`map_floats`]),
//! which needs a tape a GPU can run. Effects, captures, exact numbers, units
//! and tensors stay in the interpreter.
mod facts;

use self::facts::BoolEvidence;
use self::facts::PathFacts;
use crate::fxhash::FxHashMap;
use crate::value::NumKind;
use crate::value::NumVal;
use crate::value::Value;
use aevia_dim::Dim;
use aevia_ir::Atom;
use aevia_ir::Block;
use aevia_ir::CallKind;
use aevia_ir::Capture;
use aevia_ir::Function;
use aevia_ir::Pattern;
use aevia_ir::Rhs;
use aevia_ir::Stmt;
use aevia_ir::Tail;
use aevia_rssn::contract::ContractPredicate;
use aevia_rssn::contract::ContractTerm;
use aevia_rssn::contract::OperatorContract;
use aevia_rssn::deduction::FloatClassTest;
use aevia_rssn::deduction::FloatClasses;
use aevia_rssn::deduction::Relation;
use aevia_rssn::deduction::ScalarDomain;
use aevia_rssn::jit::Cmp;
use aevia_rssn::jit::Inst;
#[cfg(test)]
use aevia_rssn::jit::LoopProgram;
#[cfg(test)]
use aevia_rssn::jit::Program;
use aevia_rssn::jit::Reg;
use aevia_syntax::Span;
use aevia_syntax::ast::BinOp;
use aevia_syntax::ast::PatLit;
use aevia_syntax::ast::UnOp;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::rc::Weak;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Float,
    Bool,
    Int,
}
#[derive(Clone, Copy)]
struct Operand {
    reg: Reg,
    kind: Kind,
}
struct Builder<'a> {
    insts: Vec<Inst>,
    literals: &'a [(Span, u64)],
}

impl Builder<'_> {
    fn emit(
        &mut self,
        inst: Inst,
        kind: Kind,
    ) -> Option<Operand> {
        let reg = u32::try_from(self.insts.len()).ok()?;
        self.insts.push(inst);
        Some(Operand { reg, kind })
    }

    fn atom(
        &mut self,
        atom: &Atom,
        slots: &[Option<Operand>],
    ) -> Option<Operand> {
        match atom {
            | Atom::Local(slot) => *slots.get(*slot as usize)?,
            | Atom::Float(x) => self.emit(Inst::Const(*x), Kind::Float),
            | Atom::Bool(x) => self.emit(Inst::Const(if *x { 1.0 } else { 0.0 }), Kind::Bool),
            | _ => None,
        }
    }

    fn statements(
        &mut self,
        block: &Block,
        slots: &mut [Option<Operand>],
    ) -> Option<()> {
        for stmt in &block.stmts {
            match stmt {
                | Stmt::Let(item) => {
                    let value = match &item.rhs {
                        | Rhs::Atom(atom) => self.atom(atom, slots)?,
                        | Rhs::NumericLiteral(_) => {
                            let (_, bits) =
                                self.literals.iter().find(|(span, _)| *span == item.span)?;
                            self.emit(Inst::Const(f64::from_bits(*bits)), Kind::Float)?
                        },
                        | Rhs::Unary { op, operand } => {
                            let a = self.atom(operand, slots)?;
                            match (op, a.kind) {
                                | (UnOp::Pos, Kind::Float) => a,
                                | (UnOp::Neg, Kind::Float) => {
                                    self.emit(Inst::Neg(a.reg), Kind::Float)?
                                },
                                | (UnOp::Not, Kind::Bool) => {
                                    let zero = self.emit(Inst::Const(0.0), Kind::Bool)?;
                                    self.emit(Inst::Cmp(Cmp::Eq, a.reg, zero.reg), Kind::Bool)?
                                },
                                | _ => return None,
                            }
                        },
                        | Rhs::Binary { op, left, right } => {
                            let a = self.atom(left, slots)?;
                            let b = self.atom(right, slots)?;
                            if a.kind != b.kind
                                || (a.kind == Kind::Bool && !matches!(op, BinOp::Eq | BinOp::Ne))
                            {
                                return None;
                            }
                            let (inst, kind) = match op {
                                | BinOp::Add => (Inst::Add(a.reg, b.reg), Kind::Float),
                                | BinOp::Sub => (Inst::Sub(a.reg, b.reg), Kind::Float),
                                | BinOp::Mul => (Inst::Mul(a.reg, b.reg), Kind::Float),
                                | BinOp::Div => (Inst::Div(a.reg, b.reg), Kind::Float),
                                | BinOp::Eq => (Inst::Cmp(Cmp::Eq, a.reg, b.reg), Kind::Bool),
                                | BinOp::Ne => (Inst::Cmp(Cmp::Ne, a.reg, b.reg), Kind::Bool),
                                | BinOp::Lt => (Inst::Cmp(Cmp::Lt, a.reg, b.reg), Kind::Bool),
                                | BinOp::Le => (Inst::Cmp(Cmp::Le, a.reg, b.reg), Kind::Bool),
                                | BinOp::Gt => (Inst::Cmp(Cmp::Gt, a.reg, b.reg), Kind::Bool),
                                | BinOp::Ge => (Inst::Cmp(Cmp::Ge, a.reg, b.reg), Kind::Bool),
                                | _ => return None,
                            };
                            self.emit(inst, kind)?
                        },
                        | Rhs::AndOr { op, left, right } if matches!(op, BinOp::And | BinOp::Or) =>
                        {
                            let left = self.atom(left, slots)?;
                            if left.kind != Kind::Bool {
                                return None;
                            }
                            // Only a fully pure compiled RHS may be evaluated
                            // eagerly; calls, errors and effects reject compilation.
                            let right = self.block(right, &mut slots.to_vec())?;
                            if right.kind != Kind::Bool {
                                return None;
                            }
                            let constant = self.emit(
                                Inst::Const(if matches!(op, BinOp::And) {
                                    0.0
                                } else {
                                    1.0
                                }),
                                Kind::Bool,
                            )?;
                            let (yes, no) = if matches!(op, BinOp::And) {
                                (right.reg, constant.reg)
                            } else {
                                (constant.reg, right.reg)
                            };
                            self.emit(Inst::Select(left.reg, yes, no), Kind::Bool)?
                        },
                        | Rhs::Block(block) | Rhs::Assuming { body: block, .. } => {
                            self.block(block, &mut slots.to_vec())?
                        },
                        | _ => return None,
                    };
                    *slots.get_mut(item.slot as usize)? = Some(value);
                },
                | Stmt::Bind {
                    pattern: Pattern::Bind { slot, inner: None },
                    atom,
                    ..
                } => {
                    let value = self.atom(atom, slots)?;
                    *slots.get_mut(*slot as usize)? = Some(value);
                },
                | _ => return None,
            }
        }
        Some(())
    }

    fn block(
        &mut self,
        block: &Block,
        slots: &mut [Option<Operand>],
    ) -> Option<Operand> {
        self.statements(block, slots)?;
        match &block.tail {
            | Tail::Return { atom, .. } => self.atom(atom, slots),
            | Tail::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                let c = self.atom(cond, slots)?;
                if c.kind != Kind::Bool {
                    return None;
                }
                let a = self.block(then_block, &mut slots.to_vec())?;
                let b = self.block(else_block, &mut slots.to_vec())?;
                if a.kind != b.kind {
                    return None;
                }
                self.emit(Inst::Select(c.reg, a.reg, b.reg), a.kind)
            },
            | _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Native compilation through LIR
// ---------------------------------------------------------------------------
//
// A `@jit` function is lowered to RSSN's LIR (`rssn::backend::lir`), a typed
// register machine with real branches, loops and calls, and compiled to
// machine code. Compared with a straight-line tape this means:
//
// * branches are real: only the taken arm runs, so arms may contain calls,
//   checked arithmetic and other code that must not run speculatively;
// * every self tail call becomes a jump with a fuel check, from any number of
//   call sites, and a self call in value position is a real recursive call;
// * `Int` is a native 64-bit integer whose `+ - *` are checked: an overflow
//   *bails* and the interpreter re-runs the call with arbitrary precision;
// * the elementary functions of §8 are guarded so that every case in which
//   the interpreter would not simply return `f(x)` (a domain error, an
//   extended-real special value) bails instead.
//
// Native code is pure — it reads its arguments and writes nothing — so a bail
// is invisible: the interpreter repeats the call from the same arguments.
//
// Two LIR functions are generated per activation. The *entry* (function 0)
// returns `(status, result, next arguments…, fuel left)`: status `0` is a
// value, status `k + 1` means the tail call at site `k` ran out of fuel and
// the interpreter continues the trampoline from the returned arguments. The
// *value* form (function 1) returns the result alone; it serves recursive
// calls in value position, and running out of fuel there bails.

use aevia_rssn::jit::lir;
use aevia_rssn::jit::lir::FunctionBuilder;
use aevia_rssn::jit::lir::Inst as L;
use aevia_rssn::jit::lir::Reg as LReg;
use aevia_rssn::jit::lir::Ty;

/// A numeric literal resolved under one activation.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lit {
    /// A `Float`, by its exact bits (so `-0.0` and `0.0` differ).
    F(u64),
    /// An `Int` that fits 64 bits.
    I(i64),
}

impl From<f64> for Lit {
    fn from(x: f64) -> Self {
        Self::F(x.to_bits())
    }
}

/// Bail code: the interpreter must handle this call (a domain error, an
/// unmatched `match`, fuel running out in a recursive call).
const BAIL_INTERPRET: u32 = 100;

const fn lir_ty(kind: Kind) -> Ty {
    match kind {
        | Kind::Float => Ty::F64,
        | Kind::Int => Ty::I64,
        | Kind::Bool => Ty::Bool,
    }
}

/// Whether the global `name` is the builtin of that name (not shadowed).
type BuiltinCheck<'a> = &'a mut dyn FnMut(&str) -> bool;

/// What native execution asks the interpreter before entering.
pub enum Ask<'a> {
    /// Does the self call whose callee is written at this span still call
    /// this very activation?
    IsSelf(Span),
    /// Is this global the builtin of that name?
    Builtin(&'a str),
}

/// Where a block's value goes.
#[derive(Clone, Copy)]
enum Cont {
    /// The function returns it.
    Return,
    /// It is assigned to the result register of a value-position block, and
    /// control continues at `join`.
    Assign { join: lir::BlockId },
}

#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "native log2 needs a C ABI entry point"
    )
)]
extern "C" fn log2(x: f64) -> f64 {
    x.log2()
}

#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "native log10 needs a C ABI entry point"
    )
)]
extern "C" fn log10(x: f64) -> f64 {
    x.log10()
}

/// The activation being compiled.
struct Lower<'a> {
    f: FunctionBuilder,
    function: &'a Function,
    literals: &'a [(Span, Lit)],
    builtin: BuiltinCheck<'a>,
    params: &'a [Kind],
    result: Kind,
    /// `true` for the entry form, `false` for the value form.
    entry: bool,
    head: lir::BlockId,
    head_params: Vec<LReg>,
    fuel: LReg,
    /// Spans `(call, callee)` of the self calls, in discovery order.
    sites: Vec<(Span, Span)>,
    /// The result register of the value-position block being lowered.
    assign: Vec<JoinValue>,
    /// Whether the activation contains a native tail loop.
    has_tail_loop: bool,
    /// Builtins the code calls, re-checked before every native run.
    used: Vec<String>,
    float_literals: FxHashMap<LReg, f64>,
    boolean_evidence: FxHashMap<LReg, BoolEvidence>,
    path_facts: Option<PathFacts>,
    elide_domain_checks: bool,
    float_requirements: Vec<lir::FloatRequirement>,
    contract: Option<&'a OperatorContract>,
    return_candidate: Option<FloatClasses>,
}

#[derive(Clone)]
enum LoweredValue {
    Scalar(LReg, Kind),
    Thunk(Rc<NativeThunk>),
}

struct NativeThunk {
    function: Rc<Function>,
    captures: Vec<LoweredValue>,
}

#[derive(Clone)]
struct Env {
    slots: Vec<Option<LoweredValue>>,
    captures: Vec<LoweredValue>,
}

impl Env {
    fn new(
        slots: u32,
        captures: Vec<LoweredValue>,
    ) -> Self {
        Self {
            slots: vec![None; slots as usize],
            captures,
        }
    }

    fn local(
        &self,
        slot: u32,
    ) -> Option<&LoweredValue> {
        self.slots.get(slot as usize)?.as_ref()
    }

    fn value(
        &self,
        atom: &Atom,
    ) -> Option<&LoweredValue> {
        match atom {
            | Atom::Local(slot) => self.local(*slot),
            | Atom::Capture(slot) => self.captures.get(*slot as usize),
            | _ => None,
        }
    }

    fn set(
        &mut self,
        slot: u32,
        value: LoweredValue,
    ) -> Option<()> {
        *self.slots.get_mut(slot as usize)? = Some(value);
        Some(())
    }
}

#[derive(Default)]
struct JoinValue {
    register: Option<(LReg, Kind)>,
    evidence: Option<BoolEvidence>,
    float_classes: Option<FloatClasses>,
}

impl Lower<'_> {
    fn emit(
        &mut self,
        inst: L,
        kind: Kind,
    ) -> (LReg, Kind) {
        (self.f.ins_typed(inst, lir_ty(kind)), kind)
    }

    fn float_literal(
        &mut self,
        value: f64,
    ) -> (LReg, Kind) {
        let literal = self.emit(L::F(value), Kind::Float);
        self.float_literals.insert(literal.0, value);
        literal
    }

    fn float_comparison_guard(
        &self,
        cmp: Cmp,
        a: LReg,
        b: LReg,
    ) -> Option<BoolEvidence> {
        use aevia_rssn::deduction::Operand;
        use aevia_rssn::deduction::Relation;
        let relation = match cmp {
            | Cmp::Gt => Relation::Gt,
            | Cmp::Ge => Relation::Ge,
            | Cmp::Lt => Relation::Lt,
            | Cmp::Le => Relation::Le,
            | Cmp::Eq => Relation::Eq,
            | Cmp::Ne => Relation::Ne,
        };
        let (side, literal, register) = if let Some(&literal) = self.float_literals.get(&a) {
            (Operand::Left, literal, b)
        } else if let Some(&literal) = self.float_literals.get(&b) {
            (Operand::Right, literal, a)
        } else {
            return None;
        };
        let edge = |taken| {
            let classes = FloatClasses::comparison_edge(relation, side, literal, taken);
            PathFacts::with_classes(register, classes)
        };
        Some(BoolEvidence {
            when_true: edge(true),
            when_false: edge(false),
        })
    }

    fn bool_evidence(
        &self,
        register: LReg,
    ) -> BoolEvidence {
        self.boolean_evidence
            .get(&register)
            .cloned()
            .unwrap_or_default()
    }

    fn float_classes(
        &self,
        register: LReg,
    ) -> FloatClasses {
        let literal = self
            .float_literals
            .get(&register)
            .copied()
            .map_or(FloatClasses::ANY, FloatClasses::literal);
        self.path_facts
            .as_ref()
            .map_or(literal, |facts| literal.intersect(facts.classes(register)))
    }

    fn with_path<T>(
        &mut self,
        edge: Option<&PathFacts>,
        lower: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let active = PathFacts::along(self.path_facts.as_ref(), edge);
        let enclosing = std::mem::replace(&mut self.path_facts, active);
        let result = lower(self);
        self.path_facts = enclosing;
        result
    }

    fn bool_literal(
        &mut self,
        value: bool,
    ) -> (LReg, Kind) {
        let register = self.emit(L::B(value), Kind::Bool);
        self.boolean_evidence
            .insert(register.0, BoolEvidence::constant(value));
        register
    }

    fn negate_bool(
        &mut self,
        register: LReg,
    ) -> (LReg, Kind) {
        let negated = self.emit(L::Not(register), Kind::Bool);
        if let Some(evidence) = self.boolean_evidence.get(&register).cloned() {
            self.boolean_evidence.insert(negated.0, evidence.negate());
        }
        negated
    }

    /// Branches to a fresh bail block when `flag` holds.
    fn bail_if(
        &mut self,
        flag: LReg,
    ) {
        let bail = self.f.new_block();
        let next = self.f.new_block();
        self.f.branch(flag, bail, &[], next, &[]);
        self.f.switch_to(bail);
        self.f.bail(BAIL_INTERPRET);
        self.f.switch_to(next);
    }

    fn contract_guard(
        &mut self,
        predicate: &ContractPredicate,
    ) -> Option<()> {
        if let ContractPredicate::All(parts) = predicate {
            for part in parts {
                self.contract_guard(part)?;
            }
        } else {
            let (holds, _) = self.contract_truth(predicate, None)?;
            let evidence = self.bool_evidence(holds);
            let fails = self.negate_bool(holds).0;
            self.bail_if(fails);
            self.path_facts = PathFacts::along(self.path_facts.as_ref(), evidence.on(true));
        }
        Some(())
    }

    fn check_return_contract(
        &mut self,
        value: (LReg, Kind),
    ) -> Option<()> {
        let Some(contract) = self.contract else {
            return Some(());
        };
        for clause in &contract.ensures {
            let mut active = self.bool_literal(true).0;
            for premise in &clause.when {
                let (holds, _) = self.contract_truth(premise, None)?;
                active = self.f.ins(L::And(active, holds));
            }
            let (holds, _) = self.contract_truth(&clause.then, Some(value))?;
            let unresolved_or_false = self.negate_bool(holds).0;
            let bail = self.f.ins(L::And(active, unresolved_or_false));
            self.bail_if(bail);
        }
        Some(())
    }

    // Both flags may be false. In particular, negation may not turn a
    // comparison on a nonfinite real into an established statement.
    fn contract_truth(
        &mut self,
        predicate: &ContractPredicate,
        result: Option<(LReg, Kind)>,
    ) -> Option<(LReg, LReg)> {
        use ContractPredicate as P;
        match predicate {
            | P::All(parts) | P::Any(parts) => {
                let all = matches!(predicate, P::All(_));
                let (mut yes, mut no) = (self.bool_literal(all).0, self.bool_literal(!all).0);
                for part in parts {
                    let (part_yes, part_no) = self.contract_truth(part, result)?;
                    if all {
                        yes = self.f.ins(L::And(yes, part_yes));
                        no = self.f.ins(L::Or(no, part_no));
                    } else {
                        yes = self.f.ins(L::Or(yes, part_yes));
                        no = self.f.ins(L::And(no, part_no));
                    }
                }
                Some((yes, no))
            },
            | P::Not(inner) => {
                self.contract_truth(inner, result)
                    .map(|(yes, no)| (no, yes))
            },
            | P::Domain(domain, term) => {
                let value =
                    self.contract_operand(term, self.contract_kind(term, result)?, result)?;
                let holds = match (*domain, value.1) {
                    | (ScalarDomain::Real | ScalarDomain::Integer, Kind::Int) => {
                        self.bool_literal(true).0
                    },
                    | (ScalarDomain::Real, Kind::Float) => self.elementary("is_finite", value)?.0,
                    | (ScalarDomain::NonZero, Kind::Int) => {
                        let zero = self.emit(L::I(0), Kind::Int);
                        self.binary(BinOp::Ne, value, zero)?.0
                    },
                    | (ScalarDomain::NonZero, Kind::Float) => {
                        let zero = self.float_literal(0.0);
                        let nonzero = self.binary(BinOp::Ne, value, zero)?.0;
                        let nan = self.elementary("is_nan", value)?.0;
                        let not_nan = self.f.ins(L::Not(nan));
                        self.f.ins(L::And(nonzero, not_nan))
                    },
                    | _ => return None,
                };
                Some((holds, self.negate_bool(holds).0))
            },
            | P::Compare(a, relation, b) => {
                let kind = self
                    .contract_kind(a, result)
                    .or_else(|| self.contract_kind(b, result))?;
                let a = self.contract_operand(a, kind, result)?;
                let b = self.contract_operand(b, kind, result)?;
                let binop = match relation {
                    | Relation::Eq => BinOp::Eq,
                    | Relation::Ne => BinOp::Ne,
                    | Relation::Lt => BinOp::Lt,
                    | Relation::Le => BinOp::Le,
                    | Relation::Gt => BinOp::Gt,
                    | Relation::Ge => BinOp::Ge,
                };
                let compare = self.binary(binop, a, b)?.0;
                let opposite = self.negate_bool(compare).0;
                if kind == Kind::Float {
                    let a_finite = self.elementary("is_finite", a)?.0;
                    let b_finite = self.elementary("is_finite", b)?.0;
                    let finite = self.f.ins(L::And(a_finite, b_finite));
                    let yes = self.f.ins(L::And(finite, compare));
                    let no = self.f.ins(L::And(finite, opposite));
                    for (flag, comparison) in [(yes, compare), (no, opposite)] {
                        self.boolean_evidence.insert(
                            flag,
                            BoolEvidence {
                                when_true: PathFacts::along(
                                    self.bool_evidence(a_finite).on(true),
                                    self.bool_evidence(b_finite).on(true),
                                )
                                .and_then(|both| {
                                    PathFacts::along(
                                        Some(&both),
                                        self.bool_evidence(comparison).on(true),
                                    )
                                }),
                                when_false: Some(PathFacts::default()),
                            },
                        );
                    }
                    Some((yes, no))
                } else {
                    Some((compare, opposite))
                }
            },
            | P::Function(_, _) => None,
        }
    }

    fn contract_kind(
        &self,
        term: &ContractTerm,
        result: Option<(LReg, Kind)>,
    ) -> Option<Kind> {
        match term {
            | ContractTerm::Argument(index) => self.params.get(usize::from(*index)).copied(),
            | ContractTerm::Result => result.map(|(_, kind)| kind),
            | _ => None,
        }
    }

    fn contract_operand(
        &mut self,
        term: &ContractTerm,
        kind: Kind,
        result: Option<(LReg, Kind)>,
    ) -> Option<(LReg, Kind)> {
        match term {
            | ContractTerm::Argument(index) if self.contract_kind(term, result) == Some(kind) => {
                Some((*self.head_params.get(usize::from(*index))?, kind))
            },
            | ContractTerm::Result => result.filter(|(_, found)| *found == kind),
            | ContractTerm::Rational(r) if r.denom > 0 => {
                match kind {
                    | Kind::Int if r.denom == 1 => Some(self.emit(L::I(r.numer), kind)),
                    | Kind::Float => {
                        use num_traits::ToPrimitive as _;
                        let exact = num_rational::BigRational::new(r.numer.into(), r.denom.into());
                        let value = exact.to_f64()?;
                        (num_rational::BigRational::from_float(value)? == exact)
                            .then(|| self.float_literal(value))
                    },
                    | _ => None,
                }
            },
            | _ => None,
        }
    }

    fn literal(
        &self,
        span: Span,
    ) -> Option<Lit> {
        self.literals
            .iter()
            .find(|(s, _)| *s == span)
            .map(|(_, lit)| *lit)
    }

    fn atom(
        &mut self,
        atom: &Atom,
        env: &Env,
    ) -> Option<(LReg, Kind)> {
        match atom {
            | Atom::Local(_) | Atom::Capture(_) => {
                match env.value(atom)? {
                    | LoweredValue::Scalar(reg, kind) => Some((*reg, *kind)),
                    | LoweredValue::Thunk(_) => None,
                }
            },
            | Atom::Float(x) => Some(self.float_literal(*x)),
            | Atom::Bool(x) => Some(self.bool_literal(*x)),
            | Atom::Int(x) => {
                let x = i64::try_from(x).ok()?;
                Some(self.emit(L::I(x), Kind::Int))
            },
            | _ => None,
        }
    }

    fn float(
        &mut self,
        v: (LReg, Kind),
    ) -> LReg {
        match v.1 {
            | Kind::Int => self.f.ins(L::IToF(v.0)),
            | _ => v.0,
        }
    }

    /// `a == b` on booleans.
    fn bool_eq(
        &mut self,
        a: LReg,
        b: LReg,
    ) -> LReg {
        let both = self.f.ins(L::And(a, b));
        let na = self.f.ins(L::Not(a));
        let nb = self.f.ins(L::Not(b));
        let neither = self.f.ins(L::And(na, nb));
        self.f.ins(L::Or(both, neither))
    }

    /// `plain_scalar_binary` of the interpreter, natively.
    fn binary(
        &mut self,
        op: BinOp,
        a: (LReg, Kind),
        b: (LReg, Kind),
    ) -> Option<(LReg, Kind)> {
        let cmp = match op {
            | BinOp::Eq => Some(Cmp::Eq),
            | BinOp::Ne => Some(Cmp::Ne),
            | BinOp::Lt => Some(Cmp::Lt),
            | BinOp::Le => Some(Cmp::Le),
            | BinOp::Gt => Some(Cmp::Gt),
            | BinOp::Ge => Some(Cmp::Ge),
            | _ => None,
        };
        Some(match (a.1, b.1) {
            | (Kind::Int, Kind::Int) => {
                match op {
                    | BinOp::Add => self.emit(L::IAdd(a.0, b.0), Kind::Int),
                    | BinOp::Sub => self.emit(L::ISub(a.0, b.0), Kind::Int),
                    | BinOp::Mul => self.emit(L::IMul(a.0, b.0), Kind::Int),
                    | _ => self.emit(L::ICmp(cmp?, a.0, b.0), Kind::Bool),
                }
            },
            | (Kind::Float, Kind::Float) => {
                match op {
                    | BinOp::Add => self.emit(L::FAdd(a.0, b.0), Kind::Float),
                    | BinOp::Sub => self.emit(L::FSub(a.0, b.0), Kind::Float),
                    | BinOp::Mul => self.emit(L::FMul(a.0, b.0), Kind::Float),
                    | BinOp::Div => self.emit(L::FDiv(a.0, b.0), Kind::Float),
                    | _ => {
                        let cmp = cmp?;
                        let condition = self.emit(L::FCmp(cmp, a.0, b.0), Kind::Bool);
                        if let Some(evidence) = self.float_comparison_guard(cmp, a.0, b.0) {
                            self.boolean_evidence.insert(condition.0, evidence);
                        }
                        condition
                    },
                }
            },
            | (Kind::Int, Kind::Float) | (Kind::Float, Kind::Int) => {
                // `Int` promotes to `Float` on the arithmetic path only.
                let (x, y) = (self.float(a), self.float(b));
                match op {
                    | BinOp::Add => self.emit(L::FAdd(x, y), Kind::Float),
                    | BinOp::Sub => self.emit(L::FSub(x, y), Kind::Float),
                    | BinOp::Mul => self.emit(L::FMul(x, y), Kind::Float),
                    | BinOp::Div => self.emit(L::FDiv(x, y), Kind::Float),
                    | _ => return None,
                }
            },
            | (Kind::Bool, Kind::Bool) => {
                match op {
                    | BinOp::Eq => (self.bool_eq(a.0, b.0), Kind::Bool),
                    | BinOp::Ne => {
                        let eq = self.bool_eq(a.0, b.0);
                        self.emit(L::Not(eq), Kind::Bool)
                    },
                    | _ => return None,
                }
            },
            | _ => return None,
        })
    }

    /// A guarded elementary function of a `Float`: the native result when
    /// the interpreter would return exactly `f(x)`, a bail otherwise.
    fn builtin(
        &mut self,
        name: &str,
        x: (LReg, Kind),
    ) -> Option<(LReg, Kind)> {
        self.require_builtin(name)?;
        self.elementary(name, x)
    }

    fn require_builtin(
        &mut self,
        name: &str,
    ) -> Option<()> {
        if !(self.builtin)(name) {
            return None;
        }
        if !self.used.iter().any(|u| u == name) {
            self.used.push(name.to_owned());
        }
        Some(())
    }

    fn elementary(
        &mut self,
        name: &str,
        x: (LReg, Kind),
    ) -> Option<(LReg, Kind)> {
        use aevia_rssn::jit::Intrinsic as I;
        let x = match x.1 {
            | Kind::Float => x.0,
            | _ => return None,
        };
        let classification = match name {
            | "is_finite" => Some(FloatClassTest::Finite),
            | "is_infinite" => Some(FloatClassTest::Infinite),
            | "is_nan" => Some(FloatClassTest::Nan),
            | _ => None,
        };
        if let Some(test) = classification {
            let register = match test {
                | FloatClassTest::Nan => self.f.ins(L::FCmp(Cmp::Ne, x, x)),
                | FloatClassTest::Finite | FloatClassTest::Infinite => {
                    let inf = self.f.ins(L::F(f64::INFINITY));
                    let magnitude = self.f.ins(L::FUnary(I::Abs, x));
                    let comparison = if test == FloatClassTest::Finite {
                        Cmp::Lt
                    } else {
                        Cmp::Eq
                    };
                    self.f.ins(L::FCmp(comparison, magnitude, inf))
                },
            };
            self.boolean_evidence.insert(
                register,
                BoolEvidence {
                    when_true: PathFacts::with_classes(x, test.edge(true)),
                    when_false: PathFacts::with_classes(x, test.edge(false)),
                },
            );
            return Some((register, Kind::Bool));
        }
        let classes = if self.elide_domain_checks {
            self.float_classes(x)
        } else {
            FloatClasses::ANY
        };
        let mut allowed = FloatClasses::ANY;
        let can_elide = |needed, allowed: &mut FloatClasses| {
            if !classes.confined_to(needed) {
                return false;
            }
            *allowed = allowed.intersect(needed);
            true
        };
        let unary = |i: I| L::FUnary(i, x);
        let y = match name {
            | "sqrt" => {
                if !can_elide(FloatClasses::NEGATIVE.complement(), &mut allowed) {
                    let zero = self.f.ins(L::F(0.0));
                    let negative = self.f.ins(L::FCmp(Cmp::Lt, x, zero));
                    self.bail_if(negative);
                }
                self.f.ins(unary(I::Sqrt))
            },
            | "cbrt" => self.f.ins(unary(I::Cbrt)),
            | "exp" | "ln" | "log" => {
                // §6.3.4's extended-real values at 0 and ±oo are exact
                // answers of the interpreter: leave them to it.
                if !can_elide(FloatClasses::INFINITIES.complement(), &mut allowed) {
                    let inf = self.f.ins(L::F(f64::INFINITY));
                    let magnitude = self.f.ins(L::FUnary(I::Abs, x));
                    let infinite = self.f.ins(L::FCmp(Cmp::Eq, magnitude, inf));
                    self.bail_if(infinite);
                }
                if name == "exp" {
                    self.f.ins(unary(I::Exp))
                } else {
                    if !can_elide(FloatClasses::ZEROS.complement(), &mut allowed) {
                        let zero = self.f.ins(L::F(0.0));
                        let at_zero = self.f.ins(L::FCmp(Cmp::Eq, x, zero));
                        self.bail_if(at_zero);
                    }
                    self.f.ins(unary(I::Ln))
                }
            },
            | "log2" => self.f.ins(L::Extern1(log2, x)),
            | "log10" => self.f.ins(L::Extern1(log10, x)),
            | "sin" => self.f.ins(unary(I::Sin)),
            | "cos" => self.f.ins(unary(I::Cos)),
            | "tan" => self.f.ins(unary(I::Tan)),
            | "asin" => self.f.ins(unary(I::Asin)),
            | "acos" => self.f.ins(unary(I::Acos)),
            | "atan" => self.f.ins(unary(I::Atan)),
            | "sinh" => self.f.ins(unary(I::Sinh)),
            | "cosh" => self.f.ins(unary(I::Cosh)),
            | "tanh" => self.f.ins(unary(I::Tanh)),
            | "asinh" => self.f.ins(unary(I::Asinh)),
            | "acosh" => self.f.ins(unary(I::Acosh)),
            | "atanh" => self.f.ins(unary(I::Atanh)),
            | _ => return None,
        };
        let intrinsic_domain = match name {
            | "ln" | "log" | "log2" | "log10" => Some(FloatClasses::POSITIVE_FINITE),
            | "sqrt" => Some(FloatClasses::FINITE.intersect(FloatClasses::NEGATIVE.complement())),
            | "exp" => Some(FloatClasses::FINITE),
            | "asin" | "acos" => Some(FloatClasses::UNIT_INTERVAL),
            | "acosh" => Some(FloatClasses::AT_LEAST_ONE),
            | "atanh" => Some(FloatClasses::OPEN_UNIT_INTERVAL),
            | _ => None,
        };
        let domain_verified = intrinsic_domain.is_some_and(|intrinsic| {
            let allowed_by_contract = aevia_rssn::registry()
                .unary_binary64_domain(name)
                .unwrap_or(FloatClasses::ANY);
            can_elide(intrinsic.intersect(allowed_by_contract), &mut allowed)
        });
        if !domain_verified {
            // A NaN from a non-NaN argument is the interpreter's domain error.
            let y_nan = self.f.ins(L::FCmp(Cmp::Ne, y, y));
            let x_nan = self.f.ins(L::FCmp(Cmp::Ne, x, x));
            let x_ok = self.f.ins(L::Not(x_nan));
            let domain = self.f.ins(L::And(y_nan, x_ok));
            self.bail_if(domain);
        }
        if allowed != FloatClasses::ANY {
            self.float_requirements.push(lir::FloatRequirement {
                result: y,
                argument: x,
                allowed,
            });
        }
        Some((y, Kind::Float))
    }

    /// Whether `call` calls the function being compiled.
    fn is_self_call(
        &self,
        call: &aevia_ir::Call,
    ) -> bool {
        matches!(call.kind, CallKind::Normal | CallKind::Typed { .. })
            && matches!(&call.callee, Atom::Global(callee) if **callee == *self.function.name)
            && call.args.len() == self.params.len()
    }

    /// The argument registers of a self call, checked against the
    /// parameter kinds.
    fn self_args(
        &mut self,
        call: &aevia_ir::Call,
        env: &Env,
    ) -> Option<Vec<LReg>> {
        let mut values = Vec::with_capacity(call.args.len());
        for (atom, &kind) in call.args.iter().zip(self.params) {
            let v = self.atom(atom, env)?;
            if v.1 != kind {
                return None;
            }
            values.push(v.0);
        }
        self.sites.push((call.span, call.callee_span));
        Some(values)
    }

    /// A call in value position.
    fn call_value(
        &mut self,
        call: &aevia_ir::Call,
        env: &Env,
    ) -> Option<(LReg, Kind)> {
        if self.is_self_call(call) {
            let mut args = self.self_args(call, env)?;
            args.push(self.fuel);
            let r = self
                .f
                .ins_typed(L::Call(lir::FuncId(1), args), lir_ty(self.result));
            if let Some(classes) = self.return_candidate {
                self.with_float_classes(r, classes);
            }
            return Some((r, self.result));
        }
        match (
            &call.callee,
            matches!(call.kind, CallKind::Normal),
            call.args.as_slice(),
        ) {
            | (Atom::Global(name), true, [arg]) => {
                let x = self.atom(arg, env)?;
                self.builtin(name, x)
            },
            | (Atom::Global(name), true, [condition, then]) if name == "assuming" => {
                self.require_builtin(name)?;
                self.guarded_thunks(condition, then, None, env)
            },
            | (Atom::Global(name), true, [condition, then, otherwise]) if name == "by_cases" => {
                self.require_builtin(name)?;
                self.guarded_thunks(condition, then, Some(otherwise), env)
            },
            | _ => None,
        }
    }

    fn guarded_thunks(
        &mut self,
        condition: &Atom,
        yes: &Atom,
        no: Option<&Atom>,
        env: &Env,
    ) -> Option<(LReg, Kind)> {
        let (condition, Kind::Bool) = self.atom(condition, env)? else {
            return None;
        };
        let LoweredValue::Thunk(yes) = env.value(yes)? else {
            return None;
        };
        let evidence = self.bool_evidence(condition);
        self.join_value(|lower, cont| {
            let take_yes = lower.f.new_block();
            let take_no = lower.f.new_block();
            lower.f.branch(condition, take_yes, &[], take_no, &[]);
            lower.f.switch_to(take_yes);
            lower.with_path(evidence.on(true), |lower| lower.thunk_body(yes, cont))?;
            lower.f.switch_to(take_no);
            if let Some(no) = no {
                let LoweredValue::Thunk(no) = env.value(no)? else {
                    return None;
                };
                lower.with_path(evidence.on(false), |lower| lower.thunk_body(no, cont))
            } else {
                // The interpreter retains ownership of a failed assumption's
                // diagnostic and returns it at the original call site.
                lower.f.bail(BAIL_INTERPRET);
                Some(())
            }
        })
    }

    fn thunk_body(
        &mut self,
        thunk: &NativeThunk,
        cont: Cont,
    ) -> Option<()> {
        let mut env = Env::new(thunk.function.nslots, thunk.captures.clone());
        self.block(&thunk.function.body, &mut env, cont)
    }

    fn rhs(
        &mut self,
        item: &aevia_ir::Let,
        env: &Env,
    ) -> Option<(LReg, Kind)> {
        match &item.rhs {
            | Rhs::Atom(atom) => self.atom(atom, env),
            | Rhs::NumericLiteral(_) => {
                match self.literal(item.span)? {
                    | Lit::F(bits) => Some(self.float_literal(f64::from_bits(bits))),
                    | Lit::I(x) => Some(self.emit(L::I(x), Kind::Int)),
                }
            },
            | Rhs::Unary { op, operand } => {
                let a = self.atom(operand, env)?;
                match (op, a.1) {
                    | (UnOp::Pos, Kind::Float | Kind::Int) => Some(a),
                    | (UnOp::Neg, Kind::Float) => {
                        if let Some(&value) = self.float_literals.get(&a.0) {
                            Some(self.float_literal(-value))
                        } else {
                            Some(self.emit(L::FNeg(a.0), Kind::Float))
                        }
                    },
                    | (UnOp::Neg, Kind::Int) => Some(self.emit(L::INeg(a.0), Kind::Int)),
                    | (UnOp::Not, Kind::Bool) => Some(self.negate_bool(a.0)),
                    | (UnOp::Sqrt, Kind::Float) => self.elementary("sqrt", a),
                    | _ => None,
                }
            },
            | Rhs::Binary { op, left, right } => {
                let a = self.atom(left, env)?;
                let b = self.atom(right, env)?;
                self.binary(*op, a, b)
            },
            | Rhs::AndOr { op, left, right } => {
                let a = self.atom(left, env)?;
                if a.1 != Kind::Bool {
                    return None;
                }
                // Short circuit with a real branch: the right operand runs
                // only when it decides the answer.
                let result = self.f.reg(Ty::Bool);
                let (eval, join) = (self.f.new_block(), self.f.new_block());
                let decided = self.f.ins(L::B(matches!(op, BinOp::Or)));
                self.f.assign(result, L::Copy(decided));
                match op {
                    | BinOp::And => self.f.branch(a.0, eval, &[], join, &[]),
                    | BinOp::Or => self.f.branch(a.0, join, &[], eval, &[]),
                    | _ => return None,
                }
                let evaluates_right = *op == BinOp::And;
                let left_evidence = self.bool_evidence(a.0);
                self.f.switch_to(eval);
                let value = self.with_path(left_evidence.on(evaluates_right), |lower| {
                    lower.value_block(right, env)
                })?;
                if value.1 != Kind::Bool {
                    return None;
                }
                self.f.assign(result, L::Copy(value.0));
                self.f.jump(join, &[]);
                self.f.switch_to(join);
                let skipped =
                    PathFacts::along(self.path_facts.as_ref(), left_evidence.on(!evaluates_right));
                let skipped = BoolEvidence::constant(!evaluates_right).under(skipped.as_ref());
                let evidence = self.bool_evidence(value.0).join(&skipped);
                self.boolean_evidence.insert(result, evidence);
                Some((result, Kind::Bool))
            },
            | Rhs::Call(call) => self.call_value(call, env),
            | Rhs::Block(block) | Rhs::Assuming { body: block, .. } => self.value_block(block, env),
            | _ => None,
        }
    }

    fn statements(
        &mut self,
        block: &Block,
        env: &mut Env,
    ) -> Option<()> {
        for stmt in &block.stmts {
            match stmt {
                | Stmt::Let(item) => {
                    let value = match &item.rhs {
                        | Rhs::Closure(function)
                            if function.params.is_empty() && !function.contract_boundary =>
                        {
                            let captures = function
                                .captures
                                .iter()
                                .map(|capture| {
                                    match *capture {
                                        | Capture::Local(slot) => env.local(slot).cloned(),
                                        | Capture::Capture(slot) => {
                                            env.captures.get(slot as usize).cloned()
                                        },
                                    }
                                })
                                .collect::<Option<Vec<_>>>()?;
                            LoweredValue::Thunk(Rc::new(NativeThunk {
                                function: Rc::clone(function),
                                captures,
                            }))
                        },
                        | Rhs::Atom(atom) if let Some(value) = env.value(atom) => value.clone(),
                        | _ => {
                            let (reg, kind) = self.rhs(item, env)?;
                            LoweredValue::Scalar(reg, kind)
                        },
                    };
                    env.set(item.slot, value)?;
                },
                | Stmt::Bind { pattern, atom, .. } => {
                    match pattern {
                        | Pattern::Wildcard => {},
                        | Pattern::Bind { slot, inner: None } => {
                            let value = if let Some(value) = env.value(atom) {
                                value.clone()
                            } else {
                                let (reg, kind) = self.atom(atom, env)?;
                                LoweredValue::Scalar(reg, kind)
                            };
                            env.set(*slot, value)?;
                        },
                        | _ => return None,
                    }
                },
            }
        }
        Some(())
    }

    /// Lowers a block in value position and returns its result register.
    fn value_block(
        &mut self,
        block: &Block,
        env: &Env,
    ) -> Option<(LReg, Kind)> {
        self.join_value(|lower, cont| lower.block(block, &mut env.clone(), cont))
    }

    fn join_value(
        &mut self,
        lower: impl FnOnce(&mut Self, Cont) -> Option<()>,
    ) -> Option<(LReg, Kind)> {
        let join = self.f.new_block();
        self.assign.push(JoinValue::default());
        let lowered = lower(self, Cont::Assign { join });
        let result = self.assign.pop()?;
        lowered?;
        self.f.switch_to(join);
        let value = result.register?;
        if let Some(evidence) = result.evidence {
            self.boolean_evidence.insert(value.0, evidence);
        }
        if let Some(classes) = result.float_classes {
            self.with_float_classes(value.0, classes);
        }
        Some(value)
    }

    fn with_float_classes(
        &mut self,
        register: LReg,
        classes: FloatClasses,
    ) {
        let fact = PathFacts::with_classes(register, classes);
        self.path_facts = PathFacts::along(self.path_facts.as_ref(), fact.as_ref());
    }

    /// Delivers a value to the continuation.
    fn deliver(
        &mut self,
        value: (LReg, Kind),
        cont: Cont,
    ) -> Option<()> {
        match cont {
            | Cont::Return => {
                if value.1 != self.result {
                    return None;
                }
                self.check_return_contract(value)?;
                if self.entry {
                    let status = self.f.ins(L::I(0));
                    let mut out = vec![status, value.0];
                    for &kind in self.params {
                        let zero = match kind {
                            | Kind::Float => self.f.ins(L::F(0.0)),
                            | Kind::Int => self.f.ins(L::I(0)),
                            | Kind::Bool => self.f.ins(L::B(false)),
                        };
                        out.push(zero);
                    }
                    out.push(self.fuel);
                    self.f.ret(&out);
                } else {
                    self.f.ret(&[value.0]);
                }
            },
            | Cont::Assign { join } => {
                let evidence = (value.1 == Kind::Bool)
                    .then(|| self.bool_evidence(value.0).under(self.path_facts.as_ref()));
                let classes = (value.1 == Kind::Float).then(|| self.float_classes(value.0));
                let slot = self.assign.last_mut()?;
                let target = match slot.register {
                    | Some((reg, kind)) if kind == value.1 => reg,
                    | Some(_) => return None,
                    | None => {
                        let reg = self.f.reg(lir_ty(value.1));
                        slot.register = Some((reg, value.1));
                        reg
                    },
                };
                if let Some(evidence) = evidence {
                    slot.evidence = Some(match &slot.evidence {
                        | Some(previous) => previous.join(&evidence),
                        | None => evidence,
                    });
                }
                if let Some(classes) = classes {
                    slot.float_classes = Some(
                        slot.float_classes
                            .map_or(classes, |previous| previous.union(classes)),
                    );
                }
                self.f.assign(target, L::Copy(value.0));
                self.f.jump(join, &[]);
            },
        }
        Some(())
    }

    fn block(
        &mut self,
        block: &Block,
        env: &mut Env,
        cont: Cont,
    ) -> Option<()> {
        self.statements(block, env)?;
        match &block.tail {
            | Tail::Return { atom, .. } => {
                let value = self.atom(atom, env)?;
                self.deliver(value, cont)
            },
            | Tail::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                let c = self.atom(cond, env)?;
                if c.1 != Kind::Bool {
                    return None;
                }
                let (t, e) = (self.f.new_block(), self.f.new_block());
                self.f.branch(c.0, t, &[], e, &[]);
                let evidence = self.bool_evidence(c.0);
                self.f.switch_to(t);
                self.with_path(evidence.on(true), |lower| {
                    lower.block(then_block, &mut env.clone(), cont)
                })?;
                self.f.switch_to(e);
                self.with_path(evidence.on(false), |lower| {
                    lower.block(else_block, &mut env.clone(), cont)
                })
            },
            | Tail::Match { scrutinee, arms, .. } => {
                let s = self.atom(scrutinee, env)?;
                for arm in arms {
                    let mut arm_env = env.clone();
                    // The test of the pattern.
                    let matched = match &arm.pattern {
                        | Pattern::Wildcard => None,
                        | Pattern::Bind { slot, inner: None } => {
                            arm_env.set(*slot, LoweredValue::Scalar(s.0, s.1))?;
                            None
                        },
                        | Pattern::Lit(PatLit::Int(n)) if s.1 == Kind::Int => {
                            let n = self.f.ins(L::I(i64::try_from(n).ok()?));
                            Some(self.f.ins(L::ICmp(Cmp::Eq, s.0, n)))
                        },
                        | Pattern::Lit(PatLit::Bool(b)) if s.1 == Kind::Bool => {
                            let b = self.f.ins(L::B(*b));
                            Some(self.bool_eq(s.0, b))
                        },
                        | _ => return None,
                    };
                    let (body, next) = (self.f.new_block(), self.f.new_block());
                    match matched {
                        | Some(flag) => self.f.branch(flag, body, &[], next, &[]),
                        | None => self.f.jump(body, &[]),
                    }
                    self.f.switch_to(body);
                    if let Some(guard) = &arm.guard {
                        let g = self.value_block(guard, &arm_env)?;
                        if g.1 != Kind::Bool {
                            return None;
                        }
                        let taken = self.f.new_block();
                        self.f.branch(g.0, taken, &[], next, &[]);
                        self.f.switch_to(taken);
                        let evidence = self.bool_evidence(g.0);
                        self.with_path(evidence.on(true), |lower| {
                            lower.block(&arm.body, &mut arm_env, cont)
                        })?;
                    } else {
                        self.block(&arm.body, &mut arm_env, cont)?;
                    }
                    self.f.switch_to(next);
                }
                // No arm matched: the interpreter reports it.
                self.f.bail(BAIL_INTERPRET);
                Some(())
            },
            | Tail::Call(call) => {
                if self.is_self_call(call) && matches!(cont, Cont::Return) {
                    let args = self.self_args(call, env)?;
                    let site = self.sites.len();
                    self.has_tail_loop = true;
                    // A tail jump costs one unit of fuel; with none left the
                    // interpreter continues the trampoline.
                    let zero = self.f.ins(L::I(0));
                    let empty = self.f.ins(L::ICmp(Cmp::Le, self.fuel, zero));
                    let (stop, go) = (self.f.new_block(), self.f.new_block());
                    self.f.branch(empty, stop, &[], go, &[]);
                    self.f.switch_to(stop);
                    if self.entry {
                        let status = self.f.ins(L::I(i64::try_from(site).ok()?));
                        let dummy = match self.result {
                            | Kind::Float => self.f.ins(L::F(0.0)),
                            | Kind::Int => self.f.ins(L::I(0)),
                            | Kind::Bool => self.f.ins(L::B(false)),
                        };
                        let mut out = vec![status, dummy];
                        out.extend_from_slice(&args);
                        out.push(self.fuel);
                        self.f.ret(&out);
                    } else {
                        self.f.bail(BAIL_INTERPRET);
                    }
                    self.f.switch_to(go);
                    let one = self.f.ins(L::I(1));
                    let left = self.f.ins(L::ISub(self.fuel, one));
                    let mut jump = args;
                    jump.push(left);
                    self.f.jump(self.head, &jump);
                    return Some(());
                }
                let value = self.call_value(call, env)?;
                self.deliver(value, cont)
            },
        }
    }
}

struct LoweredForm {
    code: lir::Function,
    sites: Vec<(Span, Span)>,
    loops: bool,
    builtins: Vec<String>,
    requirements: Vec<lir::FloatRequirement>,
    return_candidate: Option<FloatClasses>,
}

/// Lowers one form (entry or value) of an activation.
fn lower_form(
    function: &Function,
    literals: &[(Span, Lit)],
    builtin: BuiltinCheck<'_>,
    params: &[Kind],
    result: Kind,
    entry: bool,
    elide_domain_checks: bool,
    contract: Option<&OperatorContract>,
) -> Option<LoweredForm> {
    let mut sig: Vec<Ty> = params.iter().map(|&k| lir_ty(k)).collect();
    sig.push(Ty::I64);
    let results: Vec<Ty> = if entry {
        let mut r = vec![Ty::I64, lir_ty(result)];
        r.extend(params.iter().map(|&k| lir_ty(k)));
        r.push(Ty::I64);
        r
    } else {
        vec![lir_ty(result)]
    };
    let mut f = FunctionBuilder::new(&function.name, &sig, &results);
    let head = f.new_block();
    let head_params: Vec<LReg> = params
        .iter()
        .map(|&k| f.block_param(head, lir_ty(k)))
        .collect();
    let fuel = f.block_param(head, Ty::I64);
    let args: Vec<LReg> = (0..=params.len()).map(|i| f.param(i)).collect();
    f.jump(head, &args);
    f.switch_to(head);
    let return_candidate = if elide_domain_checks && result == Kind::Float {
        contract.and_then(OperatorContract::binary64_return_candidate)
    } else {
        None
    };
    let mut lower = Lower {
        f,
        function,
        literals,
        builtin,
        params,
        result,
        entry,
        head,
        head_params,
        fuel,
        sites: Vec::new(),
        assign: Vec::new(),
        has_tail_loop: false,
        used: Vec::new(),
        float_literals: FxHashMap::default(),
        boolean_evidence: FxHashMap::default(),
        path_facts: Some(PathFacts::default()),
        elide_domain_checks,
        float_requirements: Vec::new(),
        contract,
        return_candidate,
    };
    if let Some(contract) = contract {
        for prerequisite in &contract.requires {
            lower.contract_guard(prerequisite)?;
        }
    }
    let mut env = Env::new(function.nslots, Vec::new());
    for (index, pattern) in function.params.iter().enumerate() {
        let Pattern::Bind { slot, inner: None } = pattern else {
            return None;
        };
        env.set(
            *slot,
            LoweredValue::Scalar(*lower.head_params.get(index)?, *params.get(index)?),
        )?;
    }
    lower.block(&function.body, &mut env, Cont::Return)?;
    if lower.has_tail_loop && contract.is_some_and(|contract| !contract.ensures.is_empty()) {
        // A loop collapses its caller's return boundary. The interpreter
        // retains it when multiple activations have return obligations.
        return None;
    }
    Some(LoweredForm {
        code: lower.f.finish().ok()?,
        sites: lower.sites,
        loops: lower.has_tail_loop,
        builtins: lower.used,
        requirements: lower.float_requirements,
        return_candidate,
    })
}

/// Native code for one activation.
struct Native {
    module: aevia_rssn::jit::NativeModule,
    /// Self-call sites `(call span, callee span)`; tail status `k + 1`
    /// refers to site `k` of the entry form's list.
    sites: Vec<(Span, Span)>,
    /// Whether the function has a tail self call (a native loop).
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "loop flag read by JIT unit tests")
    )]
    loops: bool,
    result: Kind,
    /// Builtins the code calls.
    used: Vec<String>,
}

fn compile_native(
    function: &Function,
    literals: &[(Span, Lit)],
    parameters: &[Kind],
    expected_result: Kind,
    builtin: BuiltinCheck<'_>,
    contract: Option<&OperatorContract>,
) -> Option<Native> {
    if !function.captures.is_empty()
        || parameters.len() != function.params.len()
        || (function.contract_boundary && contract.is_none())
    {
        return None;
    }
    let mut lower_and_verify = |elide_domain_checks| {
        let entry = lower_form(
            function,
            literals,
            &mut *builtin,
            parameters,
            expected_result,
            true,
            elide_domain_checks,
            contract,
        )?;
        let value = lower_form(
            function,
            literals,
            &mut *builtin,
            parameters,
            expected_result,
            false,
            elide_domain_checks,
            contract,
        )?;
        let module = lir::Module {
            functions: vec![entry.code, value.code],
        };
        let returns = value.return_candidate.map(|allowed| {
            lir::FloatReturn {
                function: lir::FuncId(1),
                allowed,
            }
        });
        if !module.check_float_contracts(
            &[
                (lir::FuncId(0), &entry.requirements),
                (lir::FuncId(1), &value.requirements),
            ],
            returns.as_slice(),
        ) {
            return None;
        }
        Some((module, entry.sites, entry.loops, entry.builtins))
    };
    let (module, sites, loops, used) =
        lower_and_verify(true).or_else(|| lower_and_verify(false))?;
    let module = aevia_rssn::jit::NativeModule::compile(&module)?;
    Some(Native {
        module,
        sites,
        loops,
        result: expected_result,
        used,
    })
}

/// Whether `function` compiles natively for these kinds (without builtins).
#[cfg(test)]
fn compile(
    function: &Function,
    literals: &[(Span, Lit)],
    parameters: &[Kind],
    expected_result: Kind,
) -> Option<()> {
    compile_native(
        function,
        literals,
        parameters,
        expected_result,
        &mut |_| false,
        None,
    )
    .map(|_| ())
}

/// Straight-line SSA for a pure function (no tail loop): the instruction
/// sequence and its result operand. Shared by the scalar machine-code path and
/// by [`map_floats`].
#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "keeps device tape lowering separate from batch execution"
    )
)]
fn lower_scalar(
    function: &Function,
    literals: &[(Span, u64)],
    parameters: &[Kind],
    expected_result: Kind,
) -> Option<(Vec<Inst>, Operand)> {
    if !function.jit
        || function.contract_boundary
        || !function.captures.is_empty()
        || parameters.len() != function.params.len()
    {
        return None;
    }
    let mut builder = Builder {
        insts: Vec::new(),
        literals,
    };
    let mut slots = vec![None; function.nslots as usize];
    for (index, pattern) in function.params.iter().enumerate() {
        let Pattern::Bind { slot, inner: None } = pattern else {
            return None;
        };
        let kind = *parameters.get(index)?;
        let value = builder.emit(Inst::Input(u32::try_from(index).ok()?), kind)?;
        *slots.get_mut(*slot as usize)? = Some(value);
    }
    let result = builder.block(&function.body, &mut slots)?;
    if result.kind != expected_result {
        return None;
    }
    Some((builder.insts, result))
}

/// Applies a pure `Float -> ... -> Float` function to whole columns on an RSSN
/// device (`spec/10-backend.md` §10.6.5): the batch seam behind
/// `Device.cpu_parallel`.
///
/// `columns[i][row]` is parameter `i` of row `row`. Returns `None` when the
/// function does not lower (the same conditions as `@jit`: no captures, only
/// pure `Float` arithmetic, comparisons and branches) or the device fails; the
/// caller then maps the interpreter over the rows, which gives the same
/// values on a CPU device. A device with `f32` arithmetic returns rounded
/// values, so a caller that promises bit-identical results must restrict
/// itself to the CPU devices.
///
/// No builtin calls this yet: registering `Device.map` needs entries in the
/// type and builtin tables, which the stdlib generator owns (see the spec).
#[allow(
    dead_code,
    reason = "retained for diagnostics, tests, or future host call sites"
)]
pub fn map_floats(
    function: &Function,
    literals: &[(Span, u64)],
    columns: &[&[f64]],
    device: &dyn aevia_rssn::device::Device,
) -> Option<Vec<f64>> {
    let kinds = vec![Kind::Float; function.params.len()];
    let (insts, result) = lower_scalar(function, literals, &kinds, Kind::Float)?;
    let program = aevia_rssn::device::BatchProgram::new(insts, kinds.len(), vec![result.reg])?;
    program.run(device, columns)?.into_iter().next()
}

// The weak reference guards against pointer reuse. All live and dead entries
// count toward the hard cap; machine code is never shared across threads.
const CACHE_CAP: usize = 256;

struct CacheEntry {
    fn_ptr: usize,
    owner: Weak<Function>,
    kinds: Box<[Kind]>,
    expected_result: Kind,
    literals: Box<[(Span, Lit)]>,
    contract: Option<OperatorContract>,
    native: Option<Rc<Native>>,
    referenced: bool,
}

struct ClockCache<E> {
    entries: Vec<E>,
    by_fn: FxHashMap<usize, Vec<usize>>,
    hand: usize,
}

impl<E> ClockCache<E> {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            by_fn: FxHashMap::default(),
            hand: 0,
        }
    }

    fn find_mut(
        &mut self,
        fn_ptr: usize,
        mut pred: impl FnMut(&E) -> bool,
    ) -> Option<&mut E> {
        let Self { entries, by_fn, .. } = self;
        let slots = by_fn.get(&fn_ptr)?;
        for &idx in slots {
            if let Some(entry) = entries.get(idx)
                && pred(entry)
            {
                return entries.get_mut(idx);
            }
        }
        None
    }

    fn insert(
        &mut self,
        fn_ptr: usize,
        new_entry: E,
        is_evictable: impl Fn(&E) -> bool,
        clear_ref: impl Fn(&mut E),
        entry_fn_ptr: impl Fn(&E) -> usize,
    ) {
        if self.entries.len() < CACHE_CAP {
            let idx = self.entries.len();
            self.entries.push(new_entry);
            self.by_fn.entry(fn_ptr).or_default().push(idx);
            return;
        }
        let len = self.entries.len();
        let mut evicted_idx = None;
        for _ in 0..=len {
            let idx = self.hand;
            let next = idx.wrapping_add(1);
            self.hand = if next >= len { 0 } else { next };
            if let Some(entry) = self.entries.get_mut(idx) {
                if is_evictable(entry) {
                    let old_fn_ptr = entry_fn_ptr(entry);
                    *entry = new_entry;
                    if let Some(slots) = self.by_fn.get_mut(&old_fn_ptr) {
                        slots.retain(|&slot| slot != idx);
                        if slots.is_empty() {
                            self.by_fn.remove(&old_fn_ptr);
                        }
                    }
                    self.by_fn.entry(fn_ptr).or_default().push(idx);
                    evicted_idx = Some(idx);
                    break;
                }
                clear_ref(entry);
            }
        }
        debug_assert!(evicted_idx.is_some());
    }

    #[cfg(test)]
    fn clear(&mut self) {
        self.entries.clear();
        self.by_fn.clear();
        self.hand = 0;
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

struct LitEntry {
    fn_ptr: usize,
    fn_owner: Weak<Function>,
    context_ptr: usize,
    context_owner: Weak<dyn Any>,
    bindings_ptr: usize,
    bindings_owner: Option<Weak<dyn Any>>,
    literals: Rc<[(Span, Lit)]>,
    referenced: bool,
}

thread_local! { static CACHE: RefCell<ClockCache<CacheEntry>> = RefCell::new(ClockCache::new()); }
thread_local! { static LIT_CACHE: RefCell<ClockCache<LitEntry>> = RefCell::new(ClockCache::new()); }
#[cfg(test)]
thread_local! { static NATIVE_LOOPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
thread_local! { static NATIVE_SCALARS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "owns specialization cache lookup and replacement"
    )
)]
fn cached_native(
    function: &Rc<Function>,
    kinds: &[Kind],
    expected_result: Kind,
    literals: &[(Span, Lit)],
    check: BuiltinCheck<'_>,
    contract: Option<&OperatorContract>,
) -> Option<Rc<Native>> {
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let fn_ptr = Rc::as_ptr(function) as usize;
        let owner = Rc::downgrade(function);
        if let Some(entry) = cache.find_mut(fn_ptr, |entry| {
            entry.expected_result == expected_result
                && entry.kinds.as_ref() == kinds
                && entry.literals.as_ref() == literals
                && entry.contract.as_ref() == contract
        }) {
            if entry.owner.ptr_eq(&owner) {
                entry.referenced = true;
                return entry.native.clone();
            }
            let native =
                compile_native(function, literals, kinds, expected_result, check, contract)
                    .map(Rc::new);
            entry.owner = owner;
            entry.native.clone_from(&native);
            entry.referenced = true;
            return native;
        }
        let native = compile_native(function, literals, kinds, expected_result, check, contract)
            .map(Rc::new);
        let new_entry = CacheEntry {
            fn_ptr,
            owner,
            kinds: kinds.into(),
            expected_result,
            literals: literals.into(),
            contract: contract.cloned(),
            native: native.clone(),
            referenced: true,
        };
        cache.insert(
            fn_ptr,
            new_entry,
            |entry| entry.owner.strong_count() == 0 || !entry.referenced,
            |entry| entry.referenced = false,
            |entry| entry.fn_ptr,
        );
        native
    })
}

/// Count warm-up entries before the checked native specialization path.
#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "keeps the native warm-up in the JIT module"
    )
)]
pub fn is_hot(function: &Function) -> bool {
    const WARMUP_CALLS: u16 = 2_000;
    if !function.captures.is_empty() {
        return false;
    }
    let calls = function.native_calls.get();
    if calls >= WARMUP_CALLS {
        return true;
    }
    function.native_calls.set(calls.saturating_add(1));
    false
}

/// Resolve numeric literals under the actual activation before consulting the
/// machine-code cache. Failure is a normal interpreter fallback and never
/// inserts a negative cache entry for a different specialization.
#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "resolves literal evidence before native dispatch"
    )
)]
pub fn specialization<T: Into<Lit>>(
    function: &Function,
    mut resolve: impl FnMut(&aevia_syntax::ast::NumberLit, Span) -> Option<T>,
) -> Option<Vec<(Span, Lit)>> {
    fn visit<T: Into<Lit>>(
        block: &Block,
        out: &mut Vec<(Span, Lit)>,
        resolve: &mut impl FnMut(&aevia_syntax::ast::NumberLit, Span) -> Option<T>,
    ) -> Option<()> {
        for stmt in &block.stmts {
            if let Stmt::Let(item) = stmt {
                match &item.rhs {
                    | Rhs::NumericLiteral(number) => {
                        out.push((item.span, resolve(number, item.span)?.into()));
                    },
                    | Rhs::Block(inner)
                    | Rhs::Assuming { body: inner, .. }
                    | Rhs::AndOr { right: inner, .. } => {
                        visit(inner, out, resolve)?;
                    },
                    | Rhs::Closure(thunk) if thunk.params.is_empty() => {
                        visit(&thunk.body, out, resolve)?;
                    },
                    | _ => {},
                }
            }
        }
        match &block.tail {
            | Tail::If {
                then_block,
                else_block,
                ..
            } => {
                visit(then_block, out, resolve)?;
                visit(else_block, out, resolve)?;
            },
            | Tail::Match { arms, .. } => {
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        visit(guard, out, resolve)?;
                    }
                    visit(&arm.body, out, resolve)?;
                }
            },
            | _ => {},
        }
        Some(())
    }
    if !function.captures.is_empty() {
        return None;
    }
    let mut literals = Vec::new();
    visit(&function.body, &mut literals, &mut resolve)?;
    Some(literals)
}

/// Cached variant of [`specialization`] keyed by function, context, and
/// active generic bindings so hot activations avoid re-walking the IR AST and
/// re-parsing numeric literals on every call.
#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "caches resolved literal evidence per function activation"
    )
)]
pub fn specialization_cached(
    function: &Rc<Function>,
    context_ptr: usize,
    context_owner: Weak<dyn Any>,
    bindings_ptr: usize,
    bindings_owner: Option<Weak<dyn Any>>,
    resolve: impl FnMut(&aevia_syntax::ast::NumberLit, Span) -> Option<Lit>,
) -> Option<Rc<[(Span, Lit)]>> {
    let fn_ptr = Rc::as_ptr(function) as usize;
    let fn_owner = Rc::downgrade(function);
    let bindings_match = |entry: &LitEntry| -> bool {
        entry.bindings_ptr == bindings_ptr
            && match (&entry.bindings_owner, &bindings_owner) {
                | (None, None) => true,
                | (Some(a), Some(b)) => a.ptr_eq(b),
                | _ => false,
            }
    };
    let hit = LIT_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let entry = cache.find_mut(fn_ptr, |entry| {
            entry.context_ptr == context_ptr
                && entry.fn_owner.ptr_eq(&fn_owner)
                && entry.context_owner.ptr_eq(&context_owner)
                && bindings_match(entry)
        })?;
        entry.referenced = true;
        Some(entry.literals.clone())
    });
    if let Some(literals) = hit {
        return Some(literals);
    }
    let resolved: Rc<[(Span, Lit)]> = Rc::from(specialization(function, resolve)?);
    LIT_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(entry) = cache.find_mut(fn_ptr, |entry| {
            entry.context_ptr == context_ptr && entry.bindings_ptr == bindings_ptr
        }) {
            entry.fn_owner = fn_owner;
            entry.context_owner = context_owner;
            entry.bindings_owner = bindings_owner;
            entry.literals = resolved.clone();
            entry.referenced = true;
            return;
        }
        let new_entry = LitEntry {
            fn_ptr,
            fn_owner,
            context_ptr,
            context_owner,
            bindings_ptr,
            bindings_owner,
            literals: resolved.clone(),
            referenced: true,
        };
        cache.insert(
            fn_ptr,
            new_entry,
            |entry| entry.fn_owner.strong_count() == 0 || !entry.referenced,
            |entry| entry.referenced = false,
            |entry| entry.fn_ptr,
        );
    });
    Some(resolved)
}

pub enum Outcome {
    Value(Value),
    Tail {
        args: Vec<Value>,
        span: Span,
        consumed: usize,
    },
}

/// [`run_with`] without access to builtins (a call of `sqrt` and the like
/// then keeps the function in the interpreter).
#[cfg(test)]
pub fn run(
    function: &Rc<Function>,
    args: &[Value],
    fuel: usize,
    literals: &[(Span, Lit)],
    expected_result: Kind,
    mut is_self: impl FnMut(Span) -> bool,
) -> Option<Outcome> {
    run_with(function, args, fuel, literals, expected_result, |ask| {
        match ask {
            | Ask::IsSelf(span) => is_self(span),
            | Ask::Builtin(_) => false,
        }
    })
}

#[cfg(test)]
fn run_with(
    function: &Rc<Function>,
    args: &[Value],
    fuel: usize,
    literals: &[(Span, Lit)],
    expected_result: Kind,
    ask: impl FnMut(Ask<'_>) -> bool,
) -> Option<Outcome> {
    run_with_contract(
        function,
        args,
        fuel,
        literals,
        expected_result,
        None,
        None,
        ask,
    )
}

/// Runs an activation natively when it compiles; `None` sends it to the
/// interpreter (it does not compile, an argument is not a plain number, a
/// self call no longer refers to this activation, or the code bailed).
///
/// `ask` answers the interpreter-side questions of [`Ask`].
#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "entry point from the IR interpreter to native execution"
    )
)]
pub fn run_with_contract(
    function: &Rc<Function>,
    args: &[Value],
    fuel: usize,
    literals: &[(Span, Lit)],
    expected_result: Kind,
    contract: Option<&OperatorContract>,
    specialization: Option<&OperatorContract>,
    mut ask: impl FnMut(Ask<'_>) -> bool,
) -> Option<Outcome> {
    use aevia_rssn::jit::lir::Value as V;
    if args.len() != function.params.len() || function.contract_boundary != contract.is_some() {
        return None;
    }
    let plain = |num: &NumVal| num.dim == Dim::one() && num.display.is_none();
    let (kinds, mut call_args): (Vec<Kind>, Vec<V<'static>>) = args
        .iter()
        .map(|value| {
            match value {
                | Value::Num(
                    num @ NumVal {
                        kind: NumKind::Float(x),
                        ..
                    },
                ) if plain(num) => Some((Kind::Float, V::F(*x))),
                | Value::Num(
                    num @ NumVal {
                        kind: NumKind::Int(x),
                        ..
                    },
                ) if plain(num) => Some((Kind::Int, V::I(i64::try_from(x).ok()?))),
                | Value::Bool(value) => Some((Kind::Bool, V::B(*value))),
                | _ => None,
            }
        })
        .collect::<Option<_>>()?;
    let limit = i64::try_from(fuel).unwrap_or(i64::MAX);
    call_args.push(V::I(limit));
    let mut check = |name: &str| ask(Ask::Builtin(name));
    let mut compile = |guards| {
        cached_native(
            function,
            &kinds,
            expected_result,
            literals,
            &mut check,
            guards,
        )
    };
    let native = specialization
        .and_then(|guards| compile(Some(guards)))
        .or_else(|| compile(contract))?;
    // Pure native code cannot rebind a name, so one check per self-call site
    // before entering is enough even in a mutable REPL scope.
    if !native
        .sites
        .iter()
        .all(|&(_, callee)| ask(Ask::IsSelf(callee)))
        || !native.used.iter().all(|name| ask(Ask::Builtin(name)))
    {
        return None;
    }
    let outcome = native.module.call(lir::FuncId(0), &mut call_args)?;
    let lir::Outcome::Returned(out) = outcome else {
        return None;
    };
    let [V::I(status), value, tail @ ..] = out.as_slice() else {
        return None;
    };
    #[cfg(test)]
    {
        let counter = if native.loops {
            &NATIVE_LOOPS
        } else {
            &NATIVE_SCALARS
        };
        counter.with(|count| count.set(count.get() + 1));
    }
    if *status == 0 {
        return Some(Outcome::Value(unpack(value, native.result)?));
    }
    let site = usize::try_from(*status).ok()?.checked_sub(1)?;
    let (span, _) = *native.sites.get(site)?;
    let (args, consumed) = tail_values(tail, &kinds, limit)?;
    Some(Outcome::Tail { args, span, consumed })
}

fn unpack(
    value: &lir::Value<'_>,
    kind: Kind,
) -> Option<Value> {
    match (value, kind) {
        | (lir::Value::F(x), Kind::Float) => Some(Value::float(*x)),
        | (lir::Value::I(x), Kind::Int) => Some(Value::int(*x)),
        | (lir::Value::B(x), Kind::Bool) => Some(Value::Bool(*x)),
        | _ => None,
    }
}

#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "validates tail-resume values at the native boundary"
    )
)]
fn tail_values(
    tail: &[lir::Value<'_>],
    kinds: &[Kind],
    limit: i64,
) -> Option<(Vec<Value>, usize)> {
    let (lir::Value::I(left), arguments) = tail.split_last()? else {
        return None;
    };
    if arguments.len() != kinds.len() || !(0..=limit).contains(left) {
        return None;
    }
    let consumed = usize::try_from(limit.checked_sub(*left)?).ok()?;
    let args = arguments
        .iter()
        .zip(kinds)
        .map(|(value, &kind)| unpack(value, kind))
        .collect::<Option<_>>()?;
    Some((args, consumed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile as compile_source;
    use aevia_ir::lower::lower_module_with_literals;

    #[test]
    fn native_contract_negation_does_not_accept_an_unordered_operand() {
        let function =
            function("@jit\n@contract(requires = !(x > 0))\nfn f(x: Float): Float = x\n");
        let contract = OperatorContract {
            requires: vec![ContractPredicate::Not(Box::new(
                ContractPredicate::Compare(
                    ContractTerm::Argument(0),
                    Relation::Gt,
                    ContractTerm::Rational(aevia_rssn::signature::Rational::int(0)),
                ),
            ))],
            ensures: Vec::new(),
        };
        let run = |arg| {
            run_with_contract(
                &function,
                &[Value::float(arg)],
                0,
                &[],
                Kind::Float,
                Some(&contract),
                None,
                |_| false,
            )
        };
        assert!(matches!(run(-1.0), Some(Outcome::Value(Value::Num(_)))));
        assert!(run(1.0).is_none());
        assert!(run(f64::NAN).is_none());
        assert!(run(f64::NEG_INFINITY).is_none());
    }

    #[test]
    fn lowering_uses_a_checked_return_bound_at_a_recursive_call_site() {
        let function = function(
            "@jit\n@contract(ensures = result > 0)\nfn f(recur: Bool, x: Float): Float = if recur then 1.0 + ln(f(false, x)) else x\n",
        );
        let contract = OperatorContract {
            requires: Vec::new(),
            ensures: vec![aevia_rssn::contract::ContractGuarantee {
                when: Vec::new(),
                then: ContractPredicate::Compare(
                    ContractTerm::Result,
                    Relation::Gt,
                    ContractTerm::Rational(aevia_rssn::signature::Rational::int(0)),
                ),
            }],
        };
        let lower = |entry| {
            lower_form(
                &function,
                &[],
                &mut |name| name == "ln",
                &[Kind::Bool, Kind::Float],
                Kind::Float,
                entry,
                true,
                Some(&contract),
            )
            .expect("native result contract")
        };
        let entry = lower(true);
        let value = lower(false);
        assert!(
            entry
                .requirements
                .iter()
                .any(|demand| demand.allowed == FloatClasses::POSITIVE_FINITE)
        );
        let module = lir::Module {
            functions: vec![entry.code, value.code],
        };
        assert!(!module.check_float_requirements(lir::FuncId(0), &entry.requirements));
        assert!(
            module.check_float_contracts(
                &[
                    (lir::FuncId(0), &entry.requirements),
                    (lir::FuncId(1), &value.requirements)
                ],
                &[lir::FloatReturn {
                    function: lir::FuncId(1),
                    allowed: value
                        .return_candidate
                        .expect("verified result class candidate"),
                }],
            )
        );
    }

    #[test]
    fn a_checked_return_specializes_a_separate_native_caller_after_generic_forwarding() {
        let source = r#"
@contract(ensures = result > 0, when = x > 0)
fn produce(x: Float): Float = x
let alias = produce
fn forward<a>(f: Float -> a, x: Float): a = f(x)
fn relay<a>(x: a): a = x
@jit
fn consumer(x: Float): Float = ln(x)
fn pipeline(x: Float): Float = consumer(relay(forward(alias, x)))
"#;
        let compilation = compile_source("native-return-evidence.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let mut interpreter = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
        assert!(
            !interpreter
                .load(compilation.module.as_ref().unwrap())
                .has_errors()
        );
        let pipeline = interpreter.eval_toplevel("pipeline").unwrap();
        let value = Value::float(4.0);
        let result = interpreter
            .apply(pipeline, vec![value.clone()], Span::default())
            .unwrap();
        assert!(
            result
                .as_f64()
                .is_some_and(|got| (got - 4.0_f64.ln()).abs() < 1e-14)
        );

        let consumer = function("@jit\nfn consumer(x: Float): Float = ln(x)\n");
        let guarded_contract = OperatorContract {
            requires: vec![ContractPredicate::Compare(
                ContractTerm::Argument(0),
                Relation::Gt,
                ContractTerm::Rational(aevia_rssn::signature::Rational::int(0)),
            )],
            ensures: Vec::new(),
        };
        let lowered = lower_form(
            &consumer,
            &[],
            &mut |name| name == "ln",
            &[Kind::Float],
            Kind::Float,
            false,
            true,
            Some(&guarded_contract),
        )
        .expect("native caller with a checked argument guard");
        assert!(
            lowered
                .requirements
                .iter()
                .any(|demand| demand.allowed == FloatClasses::POSITIVE_FINITE)
        );
        let module = lir::Module {
            functions: vec![lowered.code],
        };
        assert!(module.check_float_requirements(lir::FuncId(0), &lowered.requirements));
        assert!(
            run_with_contract(
                &consumer,
                &[Value::float(-4.0)],
                0,
                &[],
                Kind::Float,
                None,
                None,
                |ask| matches!(ask, Ask::Builtin("ln")),
            )
            .is_none()
        );
    }

    fn function(source: &str) -> Rc<Function> {
        let compilation = compile_source("jit-unit.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let checked = compilation.checked;
        let module = lower_module_with_literals(
            compilation.module.as_ref().unwrap(),
            &checked.rssn_calls,
            &checked.dictionaries,
            &checked.literal_reps,
        );
        module.fns[0].function.clone()
    }

    fn dynamic_literal_function() -> Rc<Function> {
        let span = Span::default();
        Rc::new(Function {
            name: Rc::from("dynamic_literal"),
            jit: true,
            contract_boundary: false,
            strict_contract: false,
            elided_spans: std::collections::BTreeSet::new(),
            native_calls: std::cell::Cell::new(0),
            params: vec![Pattern::Bind { slot: 0, inner: None }],
            body: Rc::new(Block {
                stmts: vec![
                    Stmt::Let(aevia_ir::Let {
                        slot: 1,
                        rhs: Rhs::NumericLiteral(aevia_syntax::ast::NumberLit::Int(1.into())),
                        span,
                    }),
                    Stmt::Let(aevia_ir::Let {
                        slot: 2,
                        rhs: Rhs::Binary {
                            op: BinOp::Add,
                            left: Atom::Local(0),
                            right: Atom::Local(1),
                        },
                        span,
                    }),
                ],
                tail: Tail::Return {
                    atom: Atom::Local(2),
                    span,
                },
            }),
            captures: Vec::new(),
            nslots: 3,
            span,
        })
    }

    #[test]
    fn map_floats_runs_a_branching_function_on_the_cpu_devices() {
        let f = function(
            "@jit
fn f(x: Float): Float = if x > 0.0 then x * 2.0 else 0.0 - x
",
        );
        let xs: Vec<f64> = (0..5000).map(|i| f64::from(i) * 0.01 - 20.0).collect();
        let none: &[(Span, u64)] = &[];
        for selector in [
            aevia_rssn::device::Selector::Cpu,
            aevia_rssn::device::Selector::CpuParallel,
        ] {
            let device = aevia_rssn::device::resolve(selector).unwrap();
            let out = map_floats(&f, none, &[&xs], &*device).unwrap();
            for (x, y) in xs.iter().zip(&out) {
                let want = if *x > 0.0 { x * 2.0 } else { 0.0 - x };
                assert_eq!(y.to_bits(), want.to_bits());
            }
        }
        // Wrong arity of columns: refused, caller falls back to the interpreter.
        let device = aevia_rssn::device::resolve(aevia_rssn::device::Selector::Cpu).unwrap();
        assert!(map_floats(&f, none, &[], &*device).is_none());
    }

    #[test]
    fn dynamic_float_literals_compile_and_cache_by_exact_bits() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        let function = dynamic_literal_function();
        assert!(specialization(&function, |_, _| None::<f64>).is_none());
        assert_eq!(CACHE.with(|cache| cache.borrow().len()), 0);
        for (literal, expected) in [(1.0_f64, 3.0_f64), (2.0, 4.0), (-0.0, 2.0), (0.0, 2.0)] {
            let constants = specialization(&function, |_, _| Some(literal)).unwrap();
            let Some(Outcome::Value(Value::Num(result))) = run(
                &function,
                &[Value::float(2.0)],
                0,
                &constants,
                Kind::Float,
                |_| true,
            ) else {
                panic!("Float specialization must execute machine code")
            };
            let NumKind::Float(result) = result.kind else {
                panic!("expected Float")
            };
            assert_eq!(result.to_bits(), expected.to_bits());
        }
        assert_eq!(CACHE.with(|cache| cache.borrow().len()), 4);
    }

    #[test]
    fn specialized_constant_preserves_negative_zero_bits() {
        let span = Span::default();
        let function = Rc::new(Function {
            name: Rc::from("signed_zero"),
            jit: true,
            contract_boundary: false,
            strict_contract: false,
            elided_spans: std::collections::BTreeSet::new(),
            native_calls: std::cell::Cell::new(0),
            params: vec![],
            body: Rc::new(Block {
                stmts: vec![Stmt::Let(aevia_ir::Let {
                    slot: 0,
                    rhs: Rhs::NumericLiteral(aevia_syntax::ast::NumberLit::Decimal("0.0".into())),
                    span,
                })],
                tail: Tail::Return {
                    atom: Atom::Local(0),
                    span,
                },
            }),
            captures: vec![],
            nslots: 1,
            span,
        });
        let constants = specialization(&function, |_, _| Some(-0.0)).unwrap();
        let Some(Outcome::Value(Value::Num(value))) =
            run(&function, &[], 0, &constants, Kind::Float, |_| true)
        else {
            panic!("expected machine-code constant")
        };
        let NumKind::Float(value) = value.kind else {
            panic!("expected Float")
        };
        assert_eq!(value.to_bits(), (-0.0_f64).to_bits());
    }

    #[test]
    fn cache_is_bounded_even_when_all_functions_are_live() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        let functions: Vec<_> = (0..270).map(|_| dynamic_literal_function()).collect();
        for function in &functions {
            // An unsupported literal-free specialization still occupies a
            // negative entry, and must not bypass the live-entry limit.
            assert!(
                run(function, &[Value::float(1.0)], 0, &[], Kind::Float, |_| {
                    true
                })
                .is_none()
            );
        }
        assert_eq!(CACHE.with(|cache| cache.borrow().len()), 256);
    }

    #[test]
    fn source_generic_float_is_compiled_after_exact_calls_without_cache_poisoning() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        let source = "@jit\nfn number<r: Rep>(): r = 1\nlet integer = number<Int>()\nlet real = number<Real>()\nlet float = number<Float>()\n";
        let compilation = compile_source("generic-jit.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let mut interp = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
        let diagnostics = interp.load(compilation.module.as_ref().unwrap());
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
        assert!(matches!(
            interp
                .eval_toplevel("integer")
                .unwrap()
                .as_num()
                .unwrap()
                .kind,
            NumKind::Int(_)
        ));
        assert!(matches!(
            interp.eval_toplevel("real").unwrap().as_num().unwrap().kind,
            NumKind::Exact(_)
        ));
        assert!(
            matches!(interp.eval_toplevel("float").unwrap().as_num().unwrap().kind, NumKind::Float(value) if value == 1.0)
        );
        CACHE.with(|cache| {
            let cache = cache.borrow();
            // The `Int` activation is native too (checked 64-bit arithmetic);
            // the exact `Real` one must stay out of the cache.
            assert_eq!(
                cache.len(),
                2,
                "exact calls must not enter the native cache"
            );
            assert!(
                cache.entries.iter().any(|entry| entry.native.is_some()),
                "Float activation must compile machine code"
            );
            assert!(cache.entries.iter().any(|entry| {
                entry
                    .literals
                    .iter()
                    .any(|(_, bits)| *bits == Lit::F(1.0_f64.to_bits()))
            }));
        });
    }

    #[test]
    fn automatic_native_execution_compiles_verified_hot_source_calls() {
        NATIVE_LOOPS.with(|count| count.set(0));
        let source = "fn sum(n: Float, acc: Float): Float = if n <= 0.0 then acc else sum(n - 1.0, acc + 0.5)\nlet result = sum(3000.0, 0.0)\n";
        let compilation = compile_source("hot-source.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let module = compilation.module.as_ref().unwrap();
        for automatic in [false, true] {
            let mut interp = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
            interp.jit_policy = if automatic {
                crate::JitPolicy::Automatic
            } else {
                crate::JitPolicy::Annotated
            };
            let diagnostics = interp.load(module);
            assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
            assert_eq!(
                interp.eval_toplevel("result").unwrap().as_f64(),
                Some(1500.0)
            );
            assert_eq!(NATIVE_LOOPS.with(|count| count.get()) > 0, automatic);
        }
    }

    #[test]
    fn source_generic_self_tail_uses_native_loop_only_with_matching_proof() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        NATIVE_LOOPS.with(|count| count.set(0));
        let source = "@jit\nfn sum<r: Rep>(n: Float, acc: r): r = if n <= 0.0 then acc else sum(n - 1.0, acc + 1)\nlet result = sum<Float>(10.0, 0.0)\n";
        let compilation = compile_source("generic-tail-jit.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let mut interp = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
        let diagnostics = interp.load(compilation.module.as_ref().unwrap());
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
        assert_eq!(interp.eval_toplevel("result").unwrap().as_f64(), Some(10.0));
        assert!(
            NATIVE_LOOPS.with(|count| count.get()) > 0,
            "generic same-proof tail recursion must execute native loop"
        );
    }

    #[test]
    fn generic_bool_and_float_activations_compile_separately() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        NATIVE_SCALARS.with(|count| count.set(0));
        let source = "@jit\nfn identity<a>(x: a): a = x\nlet integer = identity<Int>(1)\nlet boolean = identity<Bool>(true)\nlet floating = identity<Float>(2.0)\n";
        let compilation = compile_source("bool-jit-cache.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let mut interp = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
        let diagnostics = interp.load(compilation.module.as_ref().unwrap());
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
        assert!(matches!(
            interp.eval_toplevel("boolean").unwrap(),
            Value::Bool(true)
        ));
        assert_eq!(
            interp.eval_toplevel("floating").unwrap().as_f64(),
            Some(2.0)
        );
        // `Int`, `Bool` and `Float` activations each run natively.
        assert_eq!(NATIVE_SCALARS.with(|count| count.get()), 3);
        CACHE.with(|cache| {
            let cache = cache.borrow();
            assert!(cache.entries.iter().any(|entry| {
                entry.kinds.as_ref() == [Kind::Bool] && entry.expected_result == Kind::Bool
            }));
            assert!(cache.entries.iter().any(|entry| {
                entry.kinds.as_ref() == [Kind::Float] && entry.expected_result == Kind::Float
            }));
        });
    }

    #[test]
    fn boolean_tail_state_and_result_execute_natively() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        NATIVE_LOOPS.with(|count| count.set(0));
        let source = "@jit\nfn flip(n: Float, flag: Bool): Bool = if n <= 0.0 then flag else flip(n - 1.0, !flag)\nlet result = flip(3.0, false)\n";
        let compilation = compile_source("bool-jit-loop.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let mut interp = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
        let diagnostics = interp.load(compilation.module.as_ref().unwrap());
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
        assert!(matches!(
            interp.eval_toplevel("result").unwrap(),
            Value::Bool(true)
        ));
        assert!(NATIVE_LOOPS.with(|count| count.get()) > 0);
    }

    #[test]
    fn boolean_short_circuit_compiles_only_a_pure_rhs() {
        let pure = function("@jit\nfn both(a: Bool, b: Bool): Bool = a && !b\n");
        let compiled = compile(&pure, &[], &[Kind::Bool, Kind::Bool], Kind::Bool);
        assert!(compiled.is_some(), "pure boolean rhs should compile");
        let Some(Outcome::Value(Value::Bool(value))) = run(
            &pure,
            &[Value::Bool(true), Value::Bool(false)],
            0,
            &[],
            Kind::Bool,
            |_| true,
        ) else {
            panic!("expected Bool")
        };
        assert!(value);
        let effectful =
            function("@jit\nfn both(a: Bool): Bool = a && effect()\nfn effect(): Bool = true\n");
        assert!(compile(&effectful, &[], &[Kind::Bool], Kind::Bool).is_none());
    }

    #[test]
    fn native_tail_requires_exact_arguments_and_remaining_fuel() {
        use lir::Value as NativeValue;

        let exact = 9_007_199_254_740_993;
        let kinds = [Kind::Int, Kind::Bool];
        let native = [
            NativeValue::I(exact),
            NativeValue::B(true),
            NativeValue::I(2),
        ];
        let (arguments, consumed) = tail_values(&native, &kinds, 5).unwrap();
        assert_eq!(consumed, 3);
        assert!(matches!(
            arguments.as_slice(),
            [Value::Num(number), Value::Bool(true)]
                if matches!(&number.kind, NumKind::Int(value) if value.as_i64() == Some(exact))
        ));
        assert!(tail_values(&native, &[Kind::Int], 5).is_none());
        assert!(tail_values(&native, &[Kind::Int, Kind::Float], 5).is_none());
        assert!(tail_values(&native, &kinds, 1).is_none());
        let negative = [
            NativeValue::I(exact),
            NativeValue::B(true),
            NativeValue::I(-1),
        ];
        assert!(tail_values(&negative, &kinds, 5).is_none());
    }

    #[test]
    fn boolean_tail_resume_preserves_argument_kinds_and_values() {
        let bool_function = function(
            "@jit\nfn flip(n: Float, flag: Bool): Bool = if n <= 0.0 then flag else flip(n - 1.0, !flag)\n",
        );
        let Some(Outcome::Tail { args, consumed, .. }) = run(
            &bool_function,
            &[Value::float(3.0), Value::Bool(false)],
            2,
            &[],
            Kind::Bool,
            |_| true,
        ) else {
            panic!("expected fuel-limited native tail step")
        };
        assert_eq!(consumed, 2);
        // The final body is evaluated after the two permitted backedges;
        // the returned arguments belong to its pending third tail dispatch.
        assert_eq!(args[0].as_f64(), Some(0.0));
        assert!(matches!(args[1], Value::Bool(true)));
        let Some(Outcome::Value(Value::Bool(value))) =
            run(&bool_function, &args, 0, &[], Kind::Bool, |_| true)
        else {
            panic!("expected resumed boolean result")
        };
        assert!(value);

        // The established Float loop uses exactly the same pending-dispatch
        // protocol and exposes the same state at the same budget boundary.
        let float_function = function(
            "@jit\nfn flip_float(n: Float, flag: Float): Float = if n <= 0.0 then flag else flip_float(n - 1.0, 1.0 - flag)\n",
        );
        let Some(Outcome::Tail { args, consumed, .. }) = run(
            &float_function,
            &[Value::float(3.0), Value::float(0.0)],
            2,
            &[],
            Kind::Float,
            |_| true,
        ) else {
            panic!("expected fuel-limited Float tail step")
        };
        assert_eq!(consumed, 2);
        assert_eq!(args[0].as_f64(), Some(0.0));
        assert_eq!(args[1].as_f64(), Some(1.0));
        let Some(Outcome::Value(value)) =
            run(&float_function, &args, 0, &[], Kind::Float, |_| true)
        else {
            panic!("expected resumed Float result")
        };
        assert_eq!(value.as_f64(), Some(1.0));
    }

    #[test]
    fn mismatched_host_argument_never_enters_a_native_boolean_specialization() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        NATIVE_SCALARS.with(|count| count.set(0));
        let compilation = compile_source(
            "bool-jit-forged.aev",
            "@jit\nfn identity(flag: Bool): Bool = flag\n",
        );
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let mut interp = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
        let diagnostics = interp.load(compilation.module.as_ref().unwrap());
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
        let function = interp.eval_toplevel("identity").unwrap();
        let _ = interp.apply(function, vec![Value::float(1.0)], Span::default());
        assert_eq!(NATIVE_SCALARS.with(|count| count.get()), 0);
        assert!(CACHE.with(|cache| cache.borrow().is_empty()));
    }

    #[test]
    fn replacing_the_lexical_self_binding_disables_the_cached_native_loop() {
        use crate::value::Closure;
        use crate::value::ClosureBody;
        use crate::value::ClosureEnv;

        CACHE.with(|cache| cache.borrow_mut().clear());
        NATIVE_LOOPS.with(|count| count.set(0));
        let source = "@jit\nfn sum<r: Rep>(n: Float, acc: r): r = if n <= 0.0 then acc else sum(n - 1.0, acc + 1)\nlet original = sum<Float>\nlet sum = original\nlet result = original(3.0, 0.0)\n";
        let compilation = compile_source("generic-rebound-jit.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let mut interp = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
        let diagnostics = interp.load(compilation.module.as_ref().unwrap());
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
        assert_eq!(interp.eval_toplevel("result").unwrap().as_f64(), Some(3.0));
        assert!(
            NATIVE_LOOPS.with(|count| count.get()) > 0,
            "lexical shadowing must leave the earlier recursive binding available to the JIT"
        );

        let Value::Closure(selected) = interp.eval_toplevel("original").unwrap() else {
            panic!("expected the selected callable");
        };
        let (ClosureBody::Ir(function), ClosureEnv::Ir(environment)) =
            (&selected.body, &selected.env)
        else {
            panic!("expected an IR callable");
        };
        let scope = environment.scope.as_ref().expect("the module scope");
        let site = function.span;
        // Replace the declaration that the recursive reference actually reads,
        // as source registrations can do when instrumenting a function.
        let Some(Value::Closure(canonical)) =
            scope.replace_source_at("sum", site, Value::Closure(selected.clone()))
        else {
            panic!("expected to replace the original lexical binding");
        };
        assert!(Closure::same_origin(&selected, &canonical));
        assert!(!Rc::ptr_eq(&selected, &canonical));

        NATIVE_LOOPS.with(|count| count.set(0));
        let result = interp
            .apply(
                Value::Closure(selected),
                vec![Value::float(3.0), Value::float(0.0)],
                site,
            )
            .unwrap();
        assert_eq!(result.as_f64(), Some(3.0));
        assert_eq!(
            NATIVE_LOOPS.with(|count| count.get()),
            0,
            "a selected clone replacing the lexical binding must use the trampoline"
        );
    }

    #[test]
    fn invalid_tape_cannot_reach_codegen() {
        assert!(Program::compile(vec![Inst::Input(1)], 1, vec![0]).is_none());
        assert!(Program::compile(vec![Inst::Neg(0)], 0, vec![0]).is_none());
        assert!(Program::compile(vec![Inst::Input(268_435_456)], 268_435_457, vec![0]).is_none());
        assert!(Program::compile(vec![Inst::Const(1.0)], 0, vec![1]).is_none());
        let program = Program::compile(vec![Inst::Input(0)], 1, vec![0]).unwrap();
        assert!(program.call(&[]).is_none());
        assert!(program.call(&[1.0, 2.0]).is_none());
        assert_eq!(program.call(&[2.0]), Some(vec![2.0]));
    }

    #[test]
    fn native_loop_preserves_fuel_bits_and_parameter_aliasing() {
        let swap = LoopProgram::compile(
            vec![
                Inst::Input(0),
                Inst::Input(1),
                Inst::Const(1.0),
                Inst::Const(0.0),
            ],
            2,
            vec![2, 3, 1, 0],
        )
        .unwrap();
        let first = swap.run(&[1.0, 2.0], 0).unwrap();
        assert_eq!(first.outputs, vec![1.0, 0.0, 2.0, 1.0]);
        assert_eq!(first.remaining, 0);
        let second = swap.run(&[1.0, 2.0], 1).unwrap();
        assert_eq!(second.outputs, vec![1.0, 0.0, 1.0, 2.0]);
        let third = swap.run(&[1.0, 2.0], 2).unwrap();
        assert_eq!(third.outputs, vec![1.0, 0.0, 2.0, 1.0]);
        let done =
            LoopProgram::compile(vec![Inst::Const(0.0), Inst::Const(7.0)], 0, vec![0, 1]).unwrap();
        let big_fuel = (1u64 << 53) + 1;
        let result = done.run(&[], big_fuel).unwrap();
        assert_eq!(result.outputs, vec![0.0, 7.0]);
        assert_eq!(result.remaining, big_fuel);
        assert_eq!(done.run(&[], u64::MAX).unwrap().remaining, u64::MAX);
        assert!(done.run(&[1.0], 0).is_none());
        let nan_flag =
            LoopProgram::compile(vec![Inst::Const(f64::NAN), Inst::Const(7.0)], 0, vec![0, 1])
                .unwrap();
        let result = nan_flag.run(&[], 1).unwrap();
        assert!(result.outputs[0].is_nan());
        assert_eq!(result.remaining, 0);
    }

    #[test]
    fn scalar_branches_really_compile_and_execute() {
        let function =
            function("@jit\nfn f(x: Float): Float = if x > 0.0 then x * 2.0 else 0.0 - x\n");
        compile(&function, &[], &[Kind::Float], Kind::Float)
            .expect("scalar branch compiles to machine code");
        for (x, want) in [(3.0, 6.0), (-3.0, 3.0)] {
            let Some(Outcome::Value(Value::Num(NumVal {
                kind: NumKind::Float(got),
                ..
            }))) = run(&function, &[Value::float(x)], 0, &[], Kind::Float, |_| true)
            else {
                panic!("expected a native Float")
            };
            assert_eq!(got.to_bits(), f64::to_bits(want));
        }
        assert!(
            run(&function, &[Value::float(3.0)], 0, &[], Kind::Float, |_| {
                true
            })
            .is_some()
        );
    }

    #[test]
    fn tail_recursive_step_really_compiles() {
        let function = function(
            "@jit\nfn sum(n: Float, acc: Float): Float = if n <= 0.0 then acc else sum(n - 1.0, acc + n)\n",
        );
        compile(&function, &[], &[Kind::Float, Kind::Float], Kind::Float)
            .expect("tail loop compiles to machine code");
        // Fuel 2: two jumps, then the third tail call is handed back.
        let Some(Outcome::Tail { args, .. }) = run(
            &function,
            &[Value::float(3.0), Value::float(0.0)],
            2,
            &[],
            Kind::Float,
            |_| true,
        ) else {
            panic!("expected a pending tail call")
        };
        assert_eq!(
            format!("{args:?}"),
            format!("{:?}", vec![Value::float(0.0), Value::float(6.0)])
        );
        let done = run(
            &function,
            &[Value::float(3.0), Value::float(0.0)],
            3,
            &[],
            Kind::Float,
            |_| true,
        );
        assert!(
            matches!(done, Some(Outcome::Value(v)) if format!("{v:?}") == format!("{:?}", Value::float(6.0)))
        );
        assert!(matches!(
            run(
                &function,
                &[Value::float(3.0), Value::float(0.0)],
                2,
                &[],
                Kind::Float,
                |_| true
            ),
            Some(Outcome::Tail { consumed: 2, .. })
        ));
        assert!(
            run(
                &function,
                &[Value::float(3.0), Value::float(0.0)],
                2,
                &[],
                Kind::Float,
                |_| false
            )
            .is_none()
        );
    }

    #[test]
    fn calls_are_never_speculated_in_branches() {
        let function = function("@jit\nfn f(x: Float): Float = if x > 0.0 then x else sqrt(x)\n");
        assert!(compile(&function, &[], &[Kind::Float], Kind::Float).is_none());
    }

    #[test]
    fn explicitly_specialized_tail_calls_require_the_runtime_proof_guard() {
        let function = function(
            "@jit\nfn f<r: Rep>(n: Float, x: r): r = if n <= 0.0 then x else f<r>(n - 1.0, x)\n",
        );
        assert!(
            compile(&function, &[], &[Kind::Float, Kind::Float], Kind::Float).is_some(),
            "a selected self callee can be lowered without becoming a numeric operand: {function:#?}"
        );
        assert!(
            run(
                &function,
                &[Value::float(3.0), Value::float(2.0)],
                10,
                &[],
                Kind::Float,
                |_| false
            )
            .is_none()
        );
    }

    #[test]
    fn explicit_generic_self_tail_executes_only_with_the_same_selected_proof() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        NATIVE_LOOPS.with(|count| count.set(0));
        let compilation = compile_source(
            "typed-tail.aev",
            "@jit\nfn sum<r: Rep>(n: Float, acc: r): r = if n <= 0.0 then acc else sum<r>(n - 1.0, acc + 1)\nlet result = sum<Float>(10.0, 0.0)\n",
        );
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let mut interp = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
        let diagnostics = interp.load(compilation.module.as_ref().unwrap());
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
        assert_eq!(interp.eval_toplevel("result").unwrap().as_f64(), Some(10.0));
        assert!(NATIVE_LOOPS.with(|count| count.get()) > 0);
    }

    #[test]
    fn explicit_tail_cannot_change_a_phantom_binding_inside_native_code() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        NATIVE_LOOPS.with(|count| count.set(0));
        let source = "@jit\nfn f<a>(n: Float): Float = if n <= 0.0 then n else f<a>(n - 1.0)\nlet selected = f<Int>\nlet other = f<Bool>\n";
        let compilation = compile_source("phantom-tail.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "{:?}",
            compilation.diagnostics.items
        );
        let selection_span = |text: &str| {
            *compilation
                .checked
                .callable_refs
                .keys()
                .find(|span| source.get(span.start as usize..span.end as usize) == Some(text))
                .expect("checked callable selection")
        };
        let same = selection_span("f<Int>");
        let changed = selection_span("f<Bool>");
        let mut interp = crate::Interp::new(&compilation.checked).with_mode(crate::Mode::Ir);
        let diagnostics = interp.load(compilation.module.as_ref().unwrap());
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
        let selected = interp.eval_toplevel("selected").unwrap();
        let target = interp.eval_toplevel("f").unwrap();
        let Value::Closure(current) = &selected else {
            panic!("selected closure")
        };
        let mut args = vec![Value::float(3.0)];
        let proof = interp
            .prepare_function_call(&selected, &mut args, None)
            .unwrap()
            .unwrap();
        assert!(interp.self_specialization_matches(current, Some(&proof), &target, same, &args));
        assert!(
            !interp.self_specialization_matches(current, Some(&proof), &target, changed, &args),
            "equal Float signatures cannot authenticate a different phantom selection"
        );
        let crate::value::ClosureBody::Ir(function) = &current.body else {
            panic!("IR closure")
        };
        assert!(
            run(function, &args, 10, &[], Kind::Float, |_| {
                interp.self_specialization_matches(current, Some(&proof), &target, changed, &args)
            })
            .is_none()
        );
        assert_eq!(NATIVE_LOOPS.with(|count| count.get()), 0);
    }

    #[test]
    fn integers_recurse_natively_and_overflow_falls_back() {
        let function =
            function("@jit\nfn fact(n: Int): Int = if n <= 1 then 1 else n * fact(n - 1)\n");
        let literals = specialization(&function, |number, _| {
            match number {
                | aevia_syntax::ast::NumberLit::Int(v) => i64::try_from(v).ok().map(Lit::I),
                | aevia_syntax::ast::NumberLit::Decimal(_) => None,
            }
        })
        .unwrap();
        let fact = |n: i64| {
            run(
                &function,
                &[Value::int(n)],
                1000,
                &literals,
                Kind::Int,
                |_| true,
            )
        };
        assert!(
            matches!(fact(20), Some(Outcome::Value(v)) if format!("{v:?}") == format!("{:?}", Value::int(2_432_902_008_176_640_000)))
        );
        // 21! does not fit 64 bits: native code bails, the interpreter takes over.
        assert!(fact(21).is_none());
    }

    #[test]
    fn match_on_integers_and_value_position_recursion() {
        let function = function(
            "@jit
fn fib(n: Int): Int = match n with
  | 0 -> 0
  | 1 -> 1
  | _ -> fib(n - 1) + fib(n - 2)
",
        );
        let literals = specialization(&function, |number, _| {
            match number {
                | aevia_syntax::ast::NumberLit::Int(v) => i64::try_from(v).ok().map(Lit::I),
                | aevia_syntax::ast::NumberLit::Decimal(_) => None,
            }
        })
        .unwrap();
        let got = run(
            &function,
            &[Value::int(25)],
            10,
            &literals,
            Kind::Int,
            |_| true,
        );
        assert!(
            matches!(got, Some(Outcome::Value(v)) if format!("{v:?}") == format!("{:?}", Value::int(75_025)))
        );
    }

    #[test]
    fn bool_contracts_carry_captured_values_into_verified_native_arms() {
        let lowered_source = [
            ("assuming(is_finite(x) && x > 0.0, fn () => ln(x))", 1),
            (
                "by_cases(is_finite(x) && x > 0.0, fn () => ln(x), fn () => 17.0)",
                0,
            ),
        ];
        for (body, expected_bails) in lowered_source {
            let function = function(&format!("@jit\nfn f(x: Float): Float = {body}\n"));
            let form = lower_form(
                &function,
                &[],
                &mut |name| matches!(name, "assuming" | "by_cases" | "is_finite" | "ln"),
                &[Kind::Float],
                Kind::Float,
                true,
                true,
                None,
            )
            .expect("native Bool contract");
            assert!(!form.requirements.is_empty(), "{body}");
            let module = lir::Module {
                functions: vec![form.code],
            };
            assert!(
                module.check_float_requirements(lir::FuncId(0), &form.requirements),
                "{body}"
            );
            let bails = module.functions[0]
                .blocks
                .iter()
                .filter(|block| matches!(block.term, lir::Term::Bail(BAIL_INTERPRET)))
                .count();
            assert_eq!(bails, expected_bails, "{body}");
        }

        let source = r#"@jit
fn need_positive(x: Float): Float = assuming(is_finite(x) && x > 0.0, fn () => ln(x))
@jit
fn numeric_case(x: Float): Float = by_cases(is_finite(x) && x > 0.0, fn () => ln(x), fn () => 17.0)
"#;
        let program = compile_source("bool-contracts.aev", source);
        assert!(
            !program.diagnostics.has_errors(),
            "{:?}",
            program.diagnostics.items
        );
        for mode in [crate::Mode::Ast, crate::Mode::Ir] {
            let mut interpreter = crate::Interp::new(&program.checked).with_mode(mode);
            interpreter.jit_policy = crate::JitPolicy::Annotated;
            let diagnostics = interpreter.load(program.module.as_ref().unwrap());
            assert!(!diagnostics.has_errors(), "{:?}", diagnostics.items);
            let assume = interpreter.eval_toplevel("need_positive").unwrap();
            let by_cases = interpreter.eval_toplevel("numeric_case").unwrap();
            let before = NATIVE_SCALARS.with(std::cell::Cell::get);
            let positive = interpreter
                .apply(assume.clone(), vec![Value::float(4.0)], Span::default())
                .unwrap();
            assert_eq!(positive.as_f64(), Some(4.0_f64.ln()));
            let negative = interpreter
                .apply(assume, vec![Value::float(-1.0)], Span::default())
                .unwrap_err();
            assert_eq!(negative.code, "E0804");
            for input in [-1.0, -0.0, f64::INFINITY, f64::NAN] {
                let fallback = interpreter
                    .apply(by_cases.clone(), vec![Value::float(input)], Span::default())
                    .unwrap();
                assert_eq!(fallback.as_f64(), Some(17.0));
            }
            if mode == crate::Mode::Ir {
                assert_eq!(NATIVE_SCALARS.with(std::cell::Cell::get) - before, 5);
            }
        }
    }

    #[test]
    fn sqrt_only_elides_the_check_for_a_register_proven_nonnegative() {
        for (body, expected_bails) in [
            ("if x >= 0.0 then sqrt(x) else 0.0", 1),
            ("if x > 0.0 then sqrt(x) else 0.0", 1),
            ("if 0.0 <= x then sqrt(x) else 0.0", 1),
            ("if 0.0 < x then sqrt(x) else 0.0", 1),
            ("if x >= -1.0 then sqrt(x) else 0.0", 2),
            ("if x >= 0.0 then sqrt(-x) else 0.0", 2),
            ("if x >= 0.0 then sqrt(x) else sqrt(x)", 3),
            (
                "let y = if x >= 0.0 then sqrt(x) else 0.0 in y + sqrt(x)",
                3,
            ),
        ] {
            let function = function(&format!("@jit\nfn f(x: Float): Float = {body}\n"));
            let lowered = lower_form(
                &function,
                &[],
                &mut |name| name == "sqrt",
                &[Kind::Float],
                Kind::Float,
                true,
                true,
                None,
            )
            .expect("the function lowers to native LIR");
            let module = lir::Module {
                functions: vec![lowered.code],
            };
            assert!(
                module.check_float_requirements(lir::FuncId(0), &lowered.requirements),
                "{body}"
            );
            let bails = module.functions[0]
                .blocks
                .iter()
                .filter(|block| matches!(block.term, lir::Term::Bail(BAIL_INTERPRET)))
                .count();
            assert_eq!(bails, expected_bails, "{body}");
        }
    }

    #[test]
    fn native_checks_follow_boolean_joins_and_both_machine_edges() {
        for (body, expected_bails) in [
            ("if x > 0.0 && x < 10.0 then ln(x) else 0.0", 0),
            ("if x > 0.0 || x < -1.0 then sqrt(x) else 0.0", 2),
            ("if !(x < 0.0) then sqrt(x) else 0.0", 1),
            (
                "let valid = if x > 0.0 then x < 10.0 else false in if valid then ln(x) else 0.0",
                0,
            ),
            ("if x > 0.0 then ln(x) else 0.0", 2),
            ("if is_finite(x) && x > 0.0 then ln(x) else 0.0", 0),
            ("if !is_infinite(x) && x > 0.0 then ln(x) else 0.0", 0),
            ("if is_nan(x) || !is_finite(x) then 0.0 else exp(x)", 0),
            ("if is_finite(x) then ln(x) else 0.0", 2),
        ] {
            let function = function(&format!("@jit\nfn f(x: Float): Float = {body}\n"));
            let lowered = lower_form(
                &function,
                &[],
                &mut |name| {
                    matches!(
                        name,
                        "ln" | "sqrt" | "exp" | "is_finite" | "is_infinite" | "is_nan"
                    )
                },
                &[Kind::Float],
                Kind::Float,
                true,
                true,
                None,
            )
            .expect("native LIR");
            let module = lir::Module {
                functions: vec![lowered.code],
            };
            assert!(
                module.check_float_requirements(lir::FuncId(0), &lowered.requirements),
                "{body}"
            );
            let bails = module.functions[0]
                .blocks
                .iter()
                .filter(|block| matches!(block.term, lir::Term::Bail(BAIL_INTERPRET)))
                .count();
            assert_eq!(bails, expected_bails, "{body}");
        }
    }

    #[test]
    fn native_inverses_check_open_and_closed_domains() {
        for (condition, intrinsic, expected_bails) in [
            ("-1.0 <= x && x <= 1.0", "asin", 0),
            ("x >= -1.0 && 1.0 >= x", "acos", 0),
            ("x >= 1.0", "acosh", 0),
            ("x == 1.0", "acosh", 0),
            ("-1.0 < x && x < 1.0", "atanh", 0),
            ("-1.0 <= x && x <= 1.0", "atanh", 1),
            ("x >= 0.0", "acosh", 1),
            ("x <= 1.0", "asin", 1),
        ] {
            let function = function(&format!(
                "@jit\nfn f(x: Float): Float = by_cases({condition}, fn () => {intrinsic}(x), fn () => 17.0)\n"
            ));
            let lowered = lower_form(
                &function,
                &[],
                &mut |name| name == "by_cases" || name == intrinsic,
                &[Kind::Float],
                Kind::Float,
                true,
                true,
                None,
            )
            .expect("native LIR");
            let module = lir::Module {
                functions: vec![lowered.code],
            };
            assert!(
                module.check_float_requirements(lir::FuncId(0), &lowered.requirements),
                "{intrinsic} under {condition}"
            );
            let bails = module.functions[0]
                .blocks
                .iter()
                .filter(|block| matches!(block.term, lir::Term::Bail(BAIL_INTERPRET)))
                .count();
            assert_eq!(bails, expected_bails, "{intrinsic} under {condition}");
        }

        for (condition, intrinsic) in [
            ("-1.0 <= x && x <= 1.0", "asin"),
            ("x >= 1.0", "acosh"),
            ("-1.0 < x && x < 1.0", "atanh"),
        ] {
            let function = function(&format!(
                "@jit\nfn f(x: Float): Float = by_cases({condition}, fn () => {intrinsic}(x), fn () => 17.0)\n"
            ));
            for x in [
                f64::NEG_INFINITY,
                -1.0_f64.next_up(),
                -1.0,
                -1.0_f64.next_down(),
                -0.0,
                0.0,
                1.0_f64.next_down(),
                1.0,
                1.0_f64.next_up(),
                f64::INFINITY,
                f64::NAN,
            ] {
                let expected = match intrinsic {
                    | "asin" if (-1.0..=1.0).contains(&x) => x.asin(),
                    | "acosh" if x >= 1.0 => x.acosh(),
                    | "atanh" if -1.0 < x && x < 1.0 => x.atanh(),
                    | _ => 17.0,
                };
                let answer = run_with(&function, &[Value::float(x)], 0, &[], Kind::Float, |ask| {
                    matches!(ask, Ask::Builtin(_))
                });
                assert!(
                    matches!(answer, Some(Outcome::Value(Value::Num(NumVal { kind: NumKind::Float(value), .. })))
                        if value.to_bits() == expected.to_bits()),
                    "{intrinsic} at {x:?}"
                );
            }
        }
    }

    #[test]
    fn machine_classifications_choose_the_native_branch_for_every_class() {
        let sources = [
            "is_finite(x) && x > 0.0",
            "!is_infinite(x) && x > 0.0",
            "!is_nan(x) && is_finite(x) && x > 0.0",
        ];
        for condition in sources {
            let function = function(&format!(
                "@jit\nfn f(x: Float): Float = if {condition} then ln(x) else 17.0\n"
            ));
            for x in [
                f64::NAN,
                f64::NEG_INFINITY,
                -2.0,
                -0.0,
                0.0,
                f64::from_bits(1),
                2.0,
                f64::INFINITY,
            ] {
                let expected = if x.is_finite() && x > 0.0 {
                    x.ln()
                } else {
                    17.0
                };
                let answer = run_with(&function, &[Value::float(x)], 0, &[], Kind::Float, |ask| {
                    matches!(ask, Ask::Builtin(_))
                });
                assert!(
                    matches!(answer, Some(Outcome::Value(Value::Num(NumVal { kind: NumKind::Float(value), .. })))
                    if value.to_bits() == expected.to_bits()),
                    "{condition}, x={x:?}"
                );
            }
        }
    }

    #[test]
    fn sqrt_under_a_float_branch_preserves_native_result_and_fallback() {
        let specialized =
            function("@jit\nfn f(x: Float): Float = if x >= 0.0 then sqrt(x) else 17.0\n");
        let unguarded = function("@jit\nfn f(x: Float): Float = sqrt(x)\n");
        let run = |function: &Rc<Function>, x, builtin| {
            run_with(function, &[Value::float(x)], 0, &[], Kind::Float, |ask| {
                matches!(ask, Ask::Builtin("sqrt")) && builtin
            })
        };
        let result_bits = |outcome| {
            let Some(Outcome::Value(Value::Num(NumVal {
                kind: NumKind::Float(value),
                ..
            }))) = outcome
            else {
                panic!("expected a native Float");
            };
            value.to_bits()
        };
        for x in [-0.0, 0.0, 2.0, f64::INFINITY] {
            assert_eq!(
                result_bits(run(&specialized, x, true)),
                result_bits(run(&unguarded, x, true))
            );
        }
        for x in [-1.0, f64::NEG_INFINITY, f64::NAN] {
            assert_eq!(result_bits(run(&specialized, x, true)), 17.0_f64.to_bits());
        }
        assert!(run(&unguarded, -1.0, true).is_none());
        assert!(run(&specialized, 4.0, false).is_none());
    }

    #[test]
    fn float_roots_agree_in_ast_ir_and_native_code() {
        let source = r#"fn square(x: Float): Float = sqrt(x)
fn guarded_square(x: Float): Float = if x >= 0.0 then sqrt(x) else 17.0
fn cube(x: Float): Float = cbrt(x)
@jit
fn native_square(x: Float): Float = sqrt(x)
@jit
fn native_guarded_square(x: Float): Float = if x >= 0.0 then sqrt(x) else 17.0
@jit
fn native_cube(x: Float): Float = cbrt(x)
"#;
        let program = compile_source("jit-roots.aev", source);
        assert!(
            !program.diagnostics.has_errors(),
            "{:?}",
            program.diagnostics.items
        );
        let load = |mode| {
            let mut interpreter = crate::Interp::new(&program.checked).with_mode(mode);
            interpreter.jit_policy = crate::JitPolicy::Annotated;
            let loaded = interpreter.load(program.module.as_ref().unwrap());
            assert!(!loaded.has_errors(), "{:?}", loaded.items);
            interpreter
        };
        let mut ast = load(crate::Mode::Ast);
        let mut ir = load(crate::Mode::Ir);
        let invoke = |interpreter: &mut crate::Interp, name, input| {
            let function = interpreter.eval_toplevel(name).unwrap();
            interpreter
                .apply(function, vec![Value::float(input)], Span::default())
                .map(|value| value.as_f64().expect("expected a Float"))
                .map_err(|error| error.code)
        };
        let expected = |name, input: f64| {
            match name {
                | "square" if input < 0.0 => Err("E0806"),
                | "square" => Ok(input.sqrt()),
                | "guarded_square" if input >= 0.0 => Ok(input.sqrt()),
                | "guarded_square" => Ok(17.0),
                | _ => Ok(input.cbrt()),
            }
        };
        let bits = |result: Result<f64, &'static str>| {
            // A NaN payload is not part of the numeric result contract.
            result.map(|value| {
                if value.is_nan() {
                    f64::NAN.to_bits()
                } else {
                    value.to_bits()
                }
            })
        };
        for (plain, native) in [
            ("square", "native_square"),
            ("guarded_square", "native_guarded_square"),
            ("cube", "native_cube"),
        ] {
            for input in [
                f64::NEG_INFINITY,
                -27.0,
                -0.0,
                0.0,
                f64::from_bits(1),
                2.0,
                27.0,
                f64::MAX,
                f64::INFINITY,
                f64::NAN,
            ] {
                let expected = bits(expected(plain, input));
                assert_eq!(
                    bits(invoke(&mut ast, plain, input)),
                    expected,
                    "AST {plain}({input:?})"
                );
                assert_eq!(
                    bits(invoke(&mut ir, plain, input)),
                    expected,
                    "IR {plain}({input:?})"
                );
                let before = NATIVE_SCALARS.with(std::cell::Cell::get);
                assert_eq!(
                    bits(invoke(&mut ir, native, input)),
                    expected,
                    "native {plain}({input:?})"
                );
                let after = NATIVE_SCALARS.with(std::cell::Cell::get);
                assert_eq!(
                    after - before,
                    usize::from(expected.is_ok()),
                    "{plain}({input:?})"
                );
            }
        }
    }

    #[test]
    fn builtins_are_guarded_and_must_not_be_shadowed() {
        let function =
            function("@jit\nfn f(x: Float): Float = if x > 0.0 then sqrt(x) + ln(x) else exp(x)\n");
        let ask = |builtins: bool| {
            move |ask: Ask<'_>| {
                match ask {
                    | Ask::IsSelf(_) => true,
                    | Ask::Builtin(_) => builtins,
                }
            }
        };
        let f = |x: f64, builtins: bool| {
            run_with(
                &function,
                &[Value::float(x)],
                0,
                &[],
                Kind::Float,
                ask(builtins),
            )
        };
        let want = 4.0_f64.powf(0.5) + 4.0_f64.ln();
        assert!(
            matches!(f(4.0, true), Some(Outcome::Value(v)) if format!("{v:?}") == format!("{:?}", Value::float(want)))
        );
        assert!(
            matches!(f(-1.0, true), Some(Outcome::Value(v)) if format!("{v:?}") == format!("{:?}", Value::float((-1.0_f64).exp())))
        );
        // `sqrt` of +oo is fine, `ln(+oo)` is the interpreter's exact answer.
        assert!(f(f64::INFINITY, true).is_none());
        // A shadowed builtin keeps the function in the interpreter.
        CACHE.with(|cache| cache.borrow_mut().clear());
        assert!(f(4.0, false).is_none());
    }
}
