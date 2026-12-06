//! Lower source theorem quotations into the kernel's checked schema.

#![allow(
    clippy::single_call_fn,
    reason = "the schema parser, lexical analysis and kernel registration are separate validation stages"
)]

use std::collections::BTreeMap;

use rssn::graph::Graph;
use rssn::graph::NodeId;
use rssn::graph::OpId;
use rssn::graph::ScopedPattern;
use rssn::graph::ScopedTemplate;
use rssn::graph::ScopedTheorem;
use rssn::graph::SymbolId;
use rssn::graph::op::core;
use rssn::kernel::plugin::PluginError;
use rssn::kernel::plugin::SimplePlugin;

use super::Kernel;

const MAX_QUOTATION_BYTES: usize = 2_048;
const MAX_SYNTAX: usize = 96;

/// A verified theorem quoted in a source rule declaration.
/// A call to meta(f, x, ...) represents a metavariable application.
#[derive(Clone, Debug)]
pub struct SourceTheorem {
    /// A diagnostic and scheduler name.
    pub name: String,
    /// The scoped matching pattern.
    pub left: String,
    /// The proposed smaller equivalent.
    pub right: String,
    /// An optional exact condition, checked in the request's scope.
    pub condition: Option<String>,
}

impl Kernel {
    /// Add a source theorem using the ordinary Session plugin lifecycle.
    /// Registration installs a candidate and each equality is checked on use.
    ///
    /// # Errors
    /// Reports malformed quotations, binding violations and plugin conflicts.
    pub fn register_source_theorem(
        &self,
        plugin_name: &str,
        theorem: SourceTheorem,
    ) -> Result<u32, String> {
        let plugin = SimplePlugin::new(plugin_name, "0.1.0", move |registry| {
            let rule = theorem
                .compile(registry.graph())
                .map_err(PluginError::Registration)?;
            registry
                .register_scoped_theorem(&theorem.name, rule)
                .map_err(|error| PluginError::Registration(error.to_string()))
        })
        .with_description("compiled from an Aevia verified @rule");
        self.session
            .register_shared(Box::new(plugin))
            .map(|id| id.0)
            .map_err(|error| error.to_string())
    }
}

impl SourceTheorem {
    fn compile(
        &self,
        graph: &mut Graph,
    ) -> Result<ScopedTheorem, String> {
        let left = parse(graph, &self.left, "left pattern")?;
        let right = parse(graph, &self.right, "right template")?;
        let condition = self
            .condition
            .as_ref()
            .map(|text| parse(graph, text, "condition"))
            .transpose()?;
        let mut compiler = Compiler {
            graph,
            metavars: BTreeMap::new(),
            fuel: MAX_SYNTAX,
        };
        let left = compiler.read(left, &mut Vec::new(), true)?.pattern()?;
        let right = compiler.read(right, &mut Vec::new(), false)?.template();
        let theorem = ScopedTheorem::new(left, right);
        match condition {
            | None => Ok(theorem),
            | Some(condition) => {
                let condition = compiler.read(condition, &mut Vec::new(), false)?.template();
                Ok(theorem.requiring(condition))
            },
        }
    }
}

fn parse(
    graph: &mut Graph,
    text: &str,
    position: &str,
) -> Result<NodeId, String> {
    if text.len() > MAX_QUOTATION_BYTES {
        return Err(format!(
            "{position} exceeds the quoted schema limit of {MAX_QUOTATION_BYTES} bytes"
        ));
    }
    graph
        .parse(text)
        .map_err(|error| format!("{position}: {error}"))
}

enum Syntax {
    Exact(NodeId),
    Bound(usize),
    Declaration,
    Node(OpId, Vec<Self>),
    Meta(u32, Vec<Self>),
}

impl Syntax {
    fn pattern(self) -> Result<ScopedPattern, String> {
        Ok(match self {
            | Self::Exact(node) => ScopedPattern::Exact(node),
            | Self::Bound(depth) => ScopedPattern::Bound(depth),
            | Self::Declaration => ScopedPattern::Declaration,
            | Self::Node(op, children) => {
                ScopedPattern::Node(
                    op,
                    children
                        .into_iter()
                        .map(Self::pattern)
                        .collect::<Result<_, _>>()?,
                )
            },
            | Self::Meta(id, args) => {
                let arguments = args
                    .into_iter()
                    .map(|arg| {
                        match arg {
                            | Self::Bound(depth) => Ok(depth),
                            | _ => {
                                Err("a left-pattern metavariable may only take bound variables"
                                    .to_owned())
                            },
                        }
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let mut unique = arguments.clone();
                unique.sort_unstable();
                unique.dedup();
                if unique.len() != arguments.len() {
                    return Err(
                        "a left-pattern metavariable needs distinct bound variables".to_owned()
                    );
                }
                ScopedPattern::Capture { id, arguments }
            },
        })
    }

    fn template(self) -> ScopedTemplate {
        match self {
            | Self::Exact(node) => ScopedTemplate::Exact(node),
            | Self::Bound(depth) => ScopedTemplate::Bound(depth),
            | Self::Declaration => ScopedTemplate::Declaration,
            | Self::Node(op, children) => {
                ScopedTemplate::Node(op, children.into_iter().map(Self::template).collect())
            },
            | Self::Meta(id, args) => {
                ScopedTemplate::Apply {
                    id,
                    arguments: args.into_iter().map(Self::template).collect(),
                }
            },
        }
    }
}

struct Compiler<'g> {
    graph: &'g Graph,
    metavars: BTreeMap<SymbolId, u32>,
    fuel: usize,
}

impl Compiler<'_> {
    fn read(
        &mut self,
        node: NodeId,
        ambient: &mut Vec<SymbolId>,
        left: bool,
    ) -> Result<Syntax, String> {
        self.fuel = self
            .fuel
            .checked_sub(1)
            .ok_or("quoted schema has too many terms")?;
        let children = self.graph.children(node);
        let op = self.graph.op(node);
        if let Some((name, args)) = self.marker(op, children) {
            let id = self.metavariable(name, left)?;
            let args = args
                .iter()
                .map(|node| self.read(*node, ambient, left))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(Syntax::Meta(id, args));
        }
        if children.is_empty() {
            if let Some(symbol) = self.graph.as_symbol(node)
                && let Some(depth) = ambient.iter().rev().position(|bound| *bound == symbol)
            {
                return Ok(Syntax::Bound(depth));
            }
            return Ok(Syntax::Exact(node));
        }
        let binder = self.graph.ops().get(op).binder;
        let declaration = binder
            .map(|b| {
                let node = *children
                    .get(usize::from(b.var))
                    .ok_or("binder declaration is absent")?;
                self.graph
                    .as_symbol(node)
                    .ok_or("a binder declaration must be a symbol")
            })
            .transpose()?;
        let mut parts = Vec::with_capacity(children.len());
        for (index, &child) in children.iter().enumerate() {
            if let Some((binder, declaration)) = binder.zip(declaration) {
                if index == usize::from(binder.var) {
                    parts.push(Syntax::Declaration);
                    continue;
                }
                if index < u32::BITS as usize && binder.scope & (1 << index) != 0 {
                    ambient.push(declaration);
                    let body = self.read(child, ambient, left);
                    ambient.pop();
                    parts.push(body?);
                    continue;
                }
            }
            parts.push(self.read(child, ambient, left)?);
        }
        Ok(Syntax::Node(op, parts))
    }

    fn marker<'g>(
        &self,
        op: OpId,
        children: &'g [NodeId],
    ) -> Option<(Option<SymbolId>, &'g [NodeId])> {
        let args = if op == core::APPLY {
            let (head, args) = children.split_first()?;
            let symbol = self.graph.as_symbol(*head)?;
            if self.graph.interner().symbol_name(symbol) != "meta" {
                return None;
            }
            args
        } else if self.graph.ops().get(op).name.as_ref() == "meta" {
            children
        } else {
            return None;
        };
        Some(args.split_first().map_or((None, &[]), |(name, tail)| {
            (self.graph.as_symbol(*name), tail)
        }))
    }

    fn metavariable(
        &mut self,
        name: Option<SymbolId>,
        left: bool,
    ) -> Result<u32, String> {
        let name = name.ok_or("meta needs a name as its first argument")?;
        if let Some(&known) = self.metavars.get(&name) {
            return Ok(known);
        }
        if !left {
            return Err(format!(
                "metavariable {} was not captured on the left",
                self.graph.interner().symbol_name(name)
            ));
        }
        let id = u32::try_from(self.metavars.len()).map_err(|_| "too many metavariables")?;
        self.metavars.insert(name, id);
        Ok(id)
    }
}
