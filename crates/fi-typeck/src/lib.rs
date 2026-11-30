use std::collections::{HashMap, HashSet};

use fi_diagnostics::{Diagnostic, DiagnosticBag, Span};
use fi_syntax::{BinOp, Block, Effect, Expr, Function, Program, Stmt, TypeKind, TypeRef, UnOp};

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Int,
    Float,
    Bool,
    Str,
    Unit,
    Constraint,
    Record(String),
    Schema(String),
    Tools(Vec<String>),
    Tensor(Vec<usize>),
    Func(Vec<Ty>, Box<Ty>),
    Var(usize),
    Error,
}

impl Ty {
    pub fn display(&self) -> String {
        match self {
            Self::Int => "int".to_string(),
            Self::Float => "float".to_string(),
            Self::Bool => "bool".to_string(),
            Self::Str => "str".to_string(),
            Self::Unit => "unit".to_string(),
            Self::Constraint => "constraint".to_string(),
            Self::Record(name) => name.clone(),
            Self::Schema(name) => format!("schema({})", name),
            Self::Tools(names) => format!("tools({})", names.join(", ")),
            Self::Tensor(dims) => format!(
                "tensor[{}]",
                dims.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Func(params, ret) => format!(
                "fn({}) -> {}",
                params
                    .iter()
                    .map(Ty::display)
                    .collect::<Vec<_>>()
                    .join(", "),
                ret.display()
            ),
            Self::Var(id) => format!("?{}", id),
            Self::Error => "<error>".to_string(),
        }
    }

    fn is_numeric(&self) -> bool {
        matches!(self, Self::Int | Self::Float)
    }
}

#[derive(Clone)]
struct Signature {
    params: Vec<Ty>,
    ret: Ty,
    effects: Vec<Effect>,
}

struct BlockInfo {
    ty: Ty,
    returns: bool,
}

#[derive(Clone)]
struct RecordInfo {
    fields: Vec<(String, Ty)>,
}

pub fn check(program: &Program) -> DiagnosticBag {
    let mut checker = TypeChecker::new(program);
    checker.collect_records();
    checker.collect_signatures();
    checker.collect_tools();
    checker.check_prompts();
    checker.check_functions();
    checker.check_tools();
    checker.check_tests();
    checker.check_optimizations();
    checker.diagnostics
}

struct TypeChecker<'a> {
    program: &'a Program,
    diagnostics: DiagnosticBag,
    signatures: HashMap<String, Signature>,
    tool_signatures: HashMap<String, Signature>,
    records: HashMap<String, RecordInfo>,
    subst: HashMap<usize, Ty>,
    current_ret: Ty,
    declared_effects: HashSet<Effect>,
    used_effects: HashSet<Effect>,
    in_agent: bool,
}

impl<'a> TypeChecker<'a> {
    fn new(program: &'a Program) -> Self {
        Self {
            program,
            diagnostics: DiagnosticBag::new(),
            signatures: HashMap::new(),
            tool_signatures: HashMap::new(),
            records: HashMap::new(),
            subst: HashMap::new(),
            current_ret: Ty::Unit,
            declared_effects: HashSet::new(),
            used_effects: HashSet::new(),
            in_agent: false,
        }
    }

    fn resolve(&self, ty: &Ty) -> Ty {
        match ty {
            Ty::Var(id) => self
                .subst
                .get(id)
                .map_or_else(|| ty.clone(), |t| self.resolve(t)),
            other => other.clone(),
        }
    }

    fn collect_records(&mut self) {
        let records = self.program.records.clone();
        for record in &records {
            let name = record.name.name.clone();
            let mut fields = Vec::new();
            let mut field_names = HashSet::new();
            for field in &record.fields {
                let ty = self.convert_type(&field.ty);
                if !matches!(&ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Str) {
                    self.diagnostics.push(
                        Diagnostic::error("E0309", "record fields must be primitive")
                            .label(field.ty.span, "use int, float, bool, or str"),
                    );
                }
                if !field_names.insert(field.name.name.clone()) {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0307",
                            format!("duplicate field `{}` in record `{}`", field.name.name, name),
                        )
                        .label(field.name.span, "this field name is already used"),
                    );
                }
                fields.push((field.name.name.clone(), ty));
            }
            if self.records.contains_key(&name) {
                self.diagnostics.push(
                    Diagnostic::error("E0307", format!("duplicate record `{}`", name))
                        .label(record.name.span, "this name is already declared"),
                );
            }
            self.records.insert(name, RecordInfo { fields });
        }
    }

    fn collect_signatures(&mut self) {
        for function in &self.program.functions {
            let params = function
                .params
                .iter()
                .map(|p| self.convert_type(&p.ty))
                .collect();
            let ret = self.convert_type(&function.ret);
            if self
                .signatures
                .insert(
                    function.name.name.clone(),
                    Signature {
                        params,
                        ret,
                        effects: function.effects.clone(),
                    },
                )
                .is_some()
            {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0307",
                        format!("duplicate function `{}`", function.name.name),
                    )
                    .label(function.name.span, "this name is already declared"),
                );
            }
        }
        for prompt in &self.program.prompts {
            let params = prompt
                .params
                .iter()
                .map(|p| self.convert_type(&p.ty))
                .collect();
            let ret = self.convert_type(&prompt.ret);
            if self
                .signatures
                .insert(
                    prompt.name.name.clone(),
                    Signature {
                        params,
                        ret,
                        effects: Vec::new(),
                    },
                )
                .is_some()
            {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0307",
                        format!("duplicate declaration `{}`", prompt.name.name),
                    )
                    .label(prompt.name.span, "this name is already declared"),
                );
            }
        }
    }

    fn collect_tools(&mut self) {
        let tools = self.program.tools.clone();
        for tool in &tools {
            let mut params = Vec::new();
            let mut param_names = HashSet::new();
            for param in &tool.params {
                let ty = self.convert_type(&param.ty);
                if !matches!(&ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Str) {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0312",
                            "tool parameters must be int, float, bool, or str",
                        )
                        .label(
                            param.ty.span,
                            "tool arguments are generated deterministically",
                        ),
                    );
                }
                if !param_names.insert(param.name.name.clone()) {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0307",
                            format!(
                                "duplicate parameter `{}` in tool `{}`",
                                param.name.name, tool.name.name
                            ),
                        )
                        .label(param.name.span, "this parameter name is already used"),
                    );
                }
                params.push(ty);
            }
            let ret = self.convert_type(&tool.ret);
            if self.signatures.contains_key(&tool.name.name)
                || self.tool_signatures.contains_key(&tool.name.name)
                || self.records.contains_key(&tool.name.name)
            {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0307",
                        format!("duplicate declaration `{}`", tool.name.name),
                    )
                    .label(tool.name.span, "this name is already declared"),
                );
            }
            self.tool_signatures.insert(
                tool.name.name.clone(),
                Signature {
                    params,
                    ret,
                    effects: Vec::new(),
                },
            );
        }
    }

    fn convert_type(&mut self, ty: &TypeRef) -> Ty {
        match &ty.kind {
            TypeKind::Int => Ty::Int,
            TypeKind::Float => Ty::Float,
            TypeKind::Bool => Ty::Bool,
            TypeKind::Str => Ty::Str,
            TypeKind::Unit => Ty::Unit,
            TypeKind::Tensor(dims) => Ty::Tensor(dims.clone()),
            TypeKind::Named(name) if name == "?" => Ty::Error,
            TypeKind::Named(name) if self.records.contains_key(name) => Ty::Record(name.clone()),
            TypeKind::Named(name) => {
                self.diagnostics.push(
                    Diagnostic::error("E0308", format!("unknown type `{}`", name))
                        .label(ty.span, "use a built-in Fi type or a declared record"),
                );
                Ty::Error
            }
        }
    }

    fn check_functions(&mut self) {
        let functions = self.program.functions.clone();
        for function in &functions {
            self.check_function(function);
        }
    }

    fn check_tools(&mut self) {
        let tools = self.program.tools.clone();
        for tool in &tools {
            let Some(signature) = self.tool_signatures.get(&tool.name.name).cloned() else {
                continue;
            };
            let ret = signature.ret.clone();
            let params = signature.params;
            self.current_ret = ret.clone();
            self.declared_effects = HashSet::new();
            self.used_effects.clear();
            self.in_agent = false;
            let mut env = vec![HashMap::new()];
            for (param, ty) in tool.params.iter().zip(&params) {
                self.declare(&mut env, &param.name.name, ty.clone(), param.name.span);
            }
            let info = self.check_block(&tool.body, &mut env);
            if info.ty != Ty::Unit || !info.returns {
                self.unify(&info.ty, &ret, tool.body.span, "tool return type");
            }
            if !self.used_effects.is_empty() {
                self.diagnostics.push(
                    Diagnostic::error("E0406", "tool bodies must be pure")
                        .label(tool.span, "remove agent or io calls from this tool"),
                );
            }
        }
    }

    fn check_prompts(&mut self) {
        let prompts = self.program.prompts.clone();
        for prompt in &prompts {
            self.current_ret = Ty::Unit;
            self.declared_effects = HashSet::new();
            self.used_effects.clear();
            self.in_agent = false;
            let mut env = vec![HashMap::new()];
            for param in &prompt.params {
                let ty = self.convert_type(&param.ty);
                self.declare(&mut env, &param.name.name, ty, param.name.span);
            }
            let ty = self.check_expr(&prompt.body, &mut env);
            let ret = self.convert_type(&prompt.ret);
            self.unify(&ty, &ret, prompt.body.span(), "prompt return type");
            if !self.used_effects.is_empty() {
                self.diagnostics.push(
                    Diagnostic::error("E0406", "prompt bodies must be pure")
                        .label(prompt.span, "remove agent or io calls from this prompt"),
                );
            }
        }
    }

    fn check_tests(&mut self) {
        let tests = self.program.tests.clone();
        let mut names = HashSet::new();
        for test in &tests {
            if !names.insert(test.name.clone()) {
                self.diagnostics.push(
                    Diagnostic::error("E0601", format!("duplicate test `{}`", test.name))
                        .label(test.name_span, "this test name is already used"),
                );
            }
        }
        for test in &tests {
            self.current_ret = Ty::Unit;
            self.declared_effects = HashSet::from([Effect::Io, Effect::Agent]);
            self.used_effects.clear();
            self.in_agent = false;
            let mut env = vec![HashMap::new()];
            self.check_block(&test.body, &mut env);
        }
    }

    fn check_optimizations(&mut self) {
        let optimizes = self.program.optimizes.clone();
        let mut targets = HashSet::new();
        for optimize in &optimizes {
            if !self
                .program
                .prompts
                .iter()
                .any(|prompt| prompt.name.name == optimize.prompt.name)
            {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0311",
                        format!(
                            "unknown prompt `{}` in optimize block",
                            optimize.prompt.name
                        ),
                    )
                    .label(optimize.prompt.span, "declare this prompt first"),
                );
            }
            if !targets.insert(optimize.prompt.name.clone()) {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0311",
                        format!("duplicate optimize target `{}`", optimize.prompt.name),
                    )
                    .label(optimize.span, "optimize each prompt at most once"),
                );
            }
            if optimize.candidates.is_empty() {
                self.diagnostics.push(
                    Diagnostic::error("E0311", "optimize block needs at least one candidate")
                        .label(optimize.span, "add one or more candidate strings"),
                );
            }
            if optimize.metrics.is_empty() {
                self.diagnostics.push(
                    Diagnostic::error("E0311", "optimize block needs at least one metric")
                        .label(optimize.span, "name one or more existing tests"),
                );
            }
            for metric in &optimize.metrics {
                if !self.program.tests.iter().any(|test| test.name == *metric) {
                    self.diagnostics.push(
                        Diagnostic::error("E0311", format!("unknown metric test `{}`", metric))
                            .label(optimize.span, "declare a test with this name"),
                    );
                }
            }
        }
    }

    fn check_function(&mut self, function: &Function) {
        let ret = self.convert_type(&function.ret);
        self.current_ret = ret.clone();
        self.declared_effects = function.effects.iter().copied().collect();
        self.used_effects.clear();
        self.in_agent = false;

        let mut env = vec![HashMap::new()];
        for param in &function.params {
            let ty = self.convert_type(&param.ty);
            self.declare(&mut env, &param.name.name, ty, param.name.span);
        }

        let info = self.check_block(&function.body, &mut env);
        if info.ty != Ty::Unit || !info.returns {
            self.unify(&info.ty, &ret, function.body.span, "function return type");
        }
        for effect in &self.used_effects {
            if !self.declared_effects.contains(effect) {
                self.diagnostics.push(
                    Diagnostic::error("E0401", format!("undeclared effect `{}`", effect.as_str()))
                        .label(
                            function.name.span,
                            "this function uses an undeclared effect",
                        )
                        .help(format!(
                            "add `effects {}` to the function signature",
                            effect.as_str()
                        )),
                );
            }
        }
    }

    fn declare(&mut self, env: &mut [HashMap<String, Ty>], name: &str, ty: Ty, span: Span) {
        let scope = env.last_mut().unwrap();
        if scope.contains_key(name) {
            self.diagnostics.push(
                Diagnostic::error("E0307", format!("duplicate binding `{}`", name))
                    .label(span, "this name is already declared in this scope"),
            );
            return;
        }
        scope.insert(name.to_string(), ty);
    }

    fn lookup(&self, env: &[HashMap<String, Ty>], name: &str) -> Option<Ty> {
        env.iter().rev().find_map(|scope| scope.get(name).cloned())
    }

    fn check_block(&mut self, block: &Block, env: &mut Vec<HashMap<String, Ty>>) -> BlockInfo {
        env.push(HashMap::new());
        let mut returns = false;
        for stmt in &block.stmts {
            match stmt {
                Stmt::Let {
                    name, ty, value, ..
                } => {
                    let value_ty = self.check_expr(value, env);
                    let binding_ty = match ty {
                        Some(ann) => {
                            let expected = self.convert_type(ann);
                            self.unify(&value_ty, &expected, value.span(), "let binding");
                            expected
                        }
                        None => value_ty,
                    };
                    self.declare(env, &name.name, binding_ty, name.span);
                }
                Stmt::Expr { value, .. } => {
                    self.check_expr(value, env);
                }
                Stmt::Return { value, span } => {
                    let ty = self.check_expr(value, env);
                    let ret = self.current_ret.clone();
                    self.unify(&ty, &ret, *span, "return value");
                    returns = true;
                }
                Stmt::While { cond, body, span } => {
                    let cond_ty = self.check_expr(cond, env);
                    self.unify(&cond_ty, &Ty::Bool, cond.span(), "while condition");
                    let body_info = self.check_block(body, env);
                    self.unify(&body_info.ty, &Ty::Unit, *span, "while body");
                }
                Stmt::Assert { cond, span, .. } => {
                    let cond_ty = self.check_expr(cond, env);
                    self.unify(&cond_ty, &Ty::Bool, *span, "assert condition");
                }
                Stmt::Check { cond, span, .. } => {
                    let cond_ty = self.check_expr(cond, env);
                    self.unify(&cond_ty, &Ty::Bool, *span, "check condition");
                }
            }
        }
        let ty = match &block.tail {
            Some(expr) => self.check_expr(expr, env),
            None => Ty::Unit,
        };
        env.pop();
        BlockInfo { ty, returns }
    }

    fn check_expr(&mut self, expr: &Expr, env: &mut Vec<HashMap<String, Ty>>) -> Ty {
        match expr {
            Expr::Int(_, _) => Ty::Int,
            Expr::Float(_, _) => Ty::Float,
            Expr::Bool(_, _) => Ty::Bool,
            Expr::Str(_, _) => Ty::Str,
            Expr::Unit(_) => Ty::Unit,
            Expr::Var(id) => self.lookup(env, &id.name).unwrap_or_else(|| {
                if self.signatures.contains_key(&id.name) {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0305",
                            format!("`{}` is a function, not a value", id.name),
                        )
                        .label(id.span, "call it with arguments"),
                    );
                } else {
                    self.diagnostics.push(
                        Diagnostic::error("E0302", format!("unknown variable `{}`", id.name))
                            .label(id.span, "declare it with `let` before use"),
                    );
                }
                Ty::Error
            }),
            Expr::Unary { op, expr, span } => {
                let ty = self.check_expr(expr, env);
                match op {
                    UnOp::Neg => {
                        let resolved = self.resolve(&ty);
                        if !resolved.is_numeric() {
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0301",
                                    format!("cannot negate `{}`", resolved.display()),
                                )
                                .label(*span, "unary `-` requires int or float"),
                            );
                            Ty::Error
                        } else {
                            resolved
                        }
                    }
                    UnOp::Not => {
                        self.unify(&ty, &Ty::Bool, *span, "unary `!` operand");
                        Ty::Bool
                    }
                }
            }
            Expr::Binary { op, lhs, rhs, span } => {
                let lhs_ty = self.check_expr(lhs, env);
                let rhs_ty = self.check_expr(rhs, env);
                self.check_binary(*op, &lhs_ty, &rhs_ty, *span)
            }
            Expr::Call { callee, args, span } => self.check_call(callee, args, *span, env),
            Expr::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => {
                let cond_ty = self.check_expr(cond, env);
                self.unify(&cond_ty, &Ty::Bool, cond.span(), "`if` condition");
                let then_info = self.check_block(then_branch, env);
                match else_branch {
                    Some(block) => {
                        let else_info = self.check_block(block, env);
                        self.unify(
                            &then_info.ty,
                            &else_info.ty,
                            *span,
                            "branches of `if` must have the same type",
                        );
                    }
                    None => {
                        self.unify(&then_info.ty, &Ty::Unit, *span, "`if` without `else`");
                    }
                }
                then_info.ty
            }
            Expr::Block(block) => self.check_block(block, env).ty,
            Expr::Tensor(items, span) => {
                for item in items {
                    let ty = self.check_expr(item, env);
                    self.unify(&ty, &Ty::Float, item.span(), "tensor element");
                }
                if items.is_empty() {
                    self.diagnostics.push(
                        Diagnostic::error("E0503", "empty tensor literal")
                            .label(*span, "a tensor literal needs at least one element"),
                    );
                }
                Ty::Tensor(vec![items.len()])
            }
            Expr::FieldAccess { value, name, .. } => {
                let checked = self.check_expr(value, env);
                let ty = self.resolve(&checked);
                match ty {
                    Ty::Record(record) => {
                        let field_ty = self.records.get(&record).and_then(|info| {
                            info.fields
                                .iter()
                                .find(|(field_name, _)| field_name == &name.name)
                                .map(|(_, ty)| ty.clone())
                        });
                        match field_ty {
                            Some(ty) => ty,
                            None => {
                                self.diagnostics.push(
                                    Diagnostic::error(
                                        "E0309",
                                        format!("record `{}` has no field `{}`", record, name.name),
                                    )
                                    .label(name.span, "unknown field"),
                                );
                                Ty::Error
                            }
                        }
                    }
                    Ty::Error => Ty::Error,
                    other => {
                        self.diagnostics.push(
                            Diagnostic::error("E0309", "field access requires a record")
                                .label(value.span(), format!("found `{}`", other.display())),
                        );
                        Ty::Error
                    }
                }
            }
            Expr::Agent { body, span, .. } => {
                self.used_effects.insert(Effect::Agent);
                let previous = self.in_agent;
                self.in_agent = true;
                let info = self.check_block(body, env);
                self.in_agent = previous;
                self.unify(&info.ty, &Ty::Unit, *span, "agent block result");
                Ty::Unit
            }
            Expr::Chain { body, span, .. } => {
                self.require_effect(Effect::Agent, *span);
                let previous = self.in_agent;
                self.in_agent = true;
                let info = self.check_block(body, env);
                self.in_agent = previous;
                info.ty
            }
        }
    }

    fn check_binary(&mut self, op: BinOp, lhs: &Ty, rhs: &Ty, span: Span) -> Ty {
        match op {
            BinOp::Eq | BinOp::Ne => {
                self.unify(lhs, rhs, span, "comparison operands");
                Ty::Bool
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if !self.unify(lhs, rhs, span, "comparison operands") {
                    return Ty::Error;
                }
                let resolved = self.resolve(lhs);
                if !resolved.is_numeric() {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0301",
                            format!("cannot compare `{}` values", resolved.display()),
                        )
                        .label(span, "comparisons require int or float operands"),
                    );
                    return Ty::Error;
                }
                Ty::Bool
            }
            BinOp::And | BinOp::Or => {
                self.unify(lhs, &Ty::Bool, span, "logical operand");
                self.unify(rhs, &Ty::Bool, span, "logical operand");
                Ty::Bool
            }
            BinOp::Add => {
                if !self.unify(lhs, rhs, span, "addition operands") {
                    return Ty::Error;
                }
                let resolved = self.resolve(lhs);
                if !matches!(resolved, Ty::Int | Ty::Float | Ty::Str) {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0301",
                            format!("cannot use `{}` with `{}`", op.symbol(), resolved.display()),
                        )
                        .label(span, "addition requires int, float, or str operands"),
                    );
                    return Ty::Error;
                }
                resolved
            }
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                if !self.unify(lhs, rhs, span, "arithmetic operands") {
                    return Ty::Error;
                }
                let resolved = self.resolve(lhs);
                if !resolved.is_numeric() {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "E0301",
                            format!("cannot use `{}` with `{}`", op.symbol(), resolved.display()),
                        )
                        .label(span, "arithmetic requires int or float operands"),
                    );
                    return Ty::Error;
                }
                resolved
            }
        }
    }

    fn check_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        env: &mut Vec<HashMap<String, Ty>>,
    ) -> Ty {
        let name = match callee {
            Expr::Var(id) => id.name.clone(),
            _ => {
                self.check_expr(callee, env);
                self.diagnostics.push(
                    Diagnostic::error("E0305", "this expression cannot be called")
                        .label(callee.span(), "expected a function name"),
                );
                for arg in args {
                    self.check_expr(arg, env);
                }
                return Ty::Error;
            }
        };

        if name == "tools" {
            if args.is_empty() {
                self.diagnostics.push(
                    Diagnostic::error("E0312", "`tools` expects at least one tool")
                        .label(span, "write e.g. `tools(Search, Lookup)`"),
                );
                return Ty::Tools(Vec::new());
            }
            let mut names = Vec::new();
            for arg in args {
                let id = match arg {
                    Expr::Var(id) => Some(id),
                    _ => None,
                };
                let known = id.is_some_and(|id| self.tool_signatures.contains_key(&id.name));
                if !known {
                    self.diagnostics.push(
                        Diagnostic::error("E0312", "expected a declared tool name")
                            .label(arg.span(), "pass a tool declared with `tool`"),
                    );
                    continue;
                }
                let id = id.unwrap();
                if names.contains(&id.name) {
                    self.diagnostics.push(
                        Diagnostic::error("E0312", format!("duplicate tool `{}`", id.name))
                            .label(id.span, "list each tool at most once"),
                    );
                    continue;
                }
                names.push(id.name.clone());
            }
            return Ty::Tools(names);
        }

        let arg_tys: Vec<Ty> = args.iter().map(|arg| self.check_expr(arg, env)).collect();
        match name.as_str() {
            "print" => {
                self.require_effect(Effect::Io, span);
                if arg_tys.len() != 1 {
                    return self.arity_error(span, 1, arg_tys.len());
                }
                let ty = &arg_tys[0];
                if !matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Str) {
                    self.diagnostics.push(
                        Diagnostic::error("E0301", format!("cannot print `{}`", ty.display()))
                            .label(span, "`print` accepts int, float, bool, or str"),
                    );
                }
                Ty::Unit
            }
            "emit" => {
                self.require_effect(Effect::Agent, span);
                if arg_tys.len() != 1 {
                    return self.arity_error(span, 1, arg_tys.len());
                }
                self.unify(&arg_tys[0], &Ty::Str, span, "`emit` argument");
                Ty::Unit
            }
            "ask" => {
                self.require_effect(Effect::Agent, span);
                if arg_tys.is_empty() {
                    return self.arity_error(span, 1, 0);
                }
                self.unify(&arg_tys[0], &Ty::Str, span, "`ask` prompt");
                for (index, ty) in arg_tys.iter().enumerate().skip(1) {
                    self.unify(ty, &Ty::Constraint, args[index].span(), "ask constraint");
                }
                Ty::Str
            }
            "schema" => {
                if arg_tys.len() != 1 {
                    return self.arity_error(span, 1, arg_tys.len());
                }
                match args.first() {
                    Some(Expr::Str(name, _)) if self.records.contains_key(name) => {
                        Ty::Schema(name.clone())
                    }
                    Some(Expr::Str(name, span)) => {
                        self.diagnostics.push(
                            Diagnostic::error("E0308", format!("unknown type `{}`", name))
                                .label(*span, "declare it with `record` first"),
                        );
                        Ty::Error
                    }
                    _ => {
                        self.diagnostics.push(
                            Diagnostic::error("E0310", "`schema` needs a record name literal")
                                .label(span, "write e.g. `schema(\"Person\")`"),
                        );
                        Ty::Error
                    }
                }
            }
            "ask_as" => {
                self.require_effect(Effect::Agent, span);
                if arg_tys.len() != 2 {
                    return self.arity_error(span, 2, arg_tys.len());
                }
                self.unify(&arg_tys[0], &Ty::Str, span, "`ask_as` prompt");
                match self.resolve(&arg_tys[1]) {
                    Ty::Schema(name) => Ty::Record(name),
                    other => {
                        self.diagnostics.push(
                            Diagnostic::error("E0310", "`ask_as` expects a schema")
                                .label(args[1].span(), format!("found `{}`", other.display())),
                        );
                        Ty::Error
                    }
                }
            }
            "ask_tool" => {
                self.require_effect(Effect::Agent, span);
                if arg_tys.len() != 2 {
                    return self.arity_error(span, 2, arg_tys.len());
                }
                self.unify(&arg_tys[0], &Ty::Str, span, "`ask_tool` prompt");
                match self.resolve(&arg_tys[1]) {
                    Ty::Tools(names) => {
                        if names.is_empty() {
                            self.diagnostics.push(
                                Diagnostic::error("E0312", "`ask_tool` needs at least one tool")
                                    .label(args[1].span(), "call `tools` with a declared tool"),
                            );
                            return Ty::Error;
                        }
                        let Some(first) = self.tool_signatures.get(&names[0]) else {
                            return Ty::Error;
                        };
                        let ret = self.resolve(&first.ret);
                        for name in names.iter().skip(1) {
                            let Some(signature) = self.tool_signatures.get(name) else {
                                continue;
                            };
                            let other = self.resolve(&signature.ret);
                            if other != ret {
                                self.diagnostics.push(
                                    Diagnostic::error(
                                        "E0312",
                                        format!(
                                            "tool `{}` returns `{}`, but tool `{}` returns `{}`",
                                            names[0],
                                            ret.display(),
                                            name,
                                            other.display()
                                        ),
                                    )
                                    .label(args[1].span(), "listed tools must share a return type"),
                                );
                                return Ty::Error;
                            }
                        }
                        ret
                    }
                    other => {
                        self.diagnostics.push(
                            Diagnostic::error("E0312", "`ask_tool` expects a tool set")
                                .label(args[1].span(), format!("found `{}`", other.display())),
                        );
                        Ty::Error
                    }
                }
            }
            "choices" => {
                if arg_tys.is_empty() {
                    self.diagnostics.push(
                        Diagnostic::error("E0304", "`choices` expects at least one argument")
                            .label(span, "provide one or more string choices"),
                    );
                    return Ty::Constraint;
                }
                for (index, ty) in arg_tys.iter().enumerate() {
                    self.unify(ty, &Ty::Str, args[index].span(), "choice value");
                }
                Ty::Constraint
            }
            "max_tokens" => {
                if arg_tys.len() != 1 {
                    return self.arity_error(span, 1, arg_tys.len());
                }
                self.unify(&arg_tys[0], &Ty::Int, span, "`max_tokens` limit");
                Ty::Constraint
            }
            "stop_at" => {
                if arg_tys.len() != 1 {
                    return self.arity_error(span, 1, arg_tys.len());
                }
                self.unify(&arg_tys[0], &Ty::Str, span, "`stop_at` phrase");
                Ty::Constraint
            }
            "regex" => {
                if arg_tys.len() != 1 {
                    return self.arity_error(span, 1, arg_tys.len());
                }
                self.unify(&arg_tys[0], &Ty::Str, span, "`regex` pattern");
                Ty::Constraint
            }
            "decoder" => {
                if arg_tys.len() != 2 {
                    return self.arity_error(span, 2, arg_tys.len());
                }
                self.unify(&arg_tys[0], &Ty::Str, span, "`decoder` mode");
                self.unify(&arg_tys[1], &Ty::Int, span, "`decoder` width");
                Ty::Constraint
            }
            "tensor_fill" => {
                if arg_tys.len() < 2 {
                    return self.arity_error(span, 2, arg_tys.len());
                }
                let mut dims = Vec::new();
                for arg in &args[..arg_tys.len() - 1] {
                    match arg {
                        Expr::Int(value, _) if *value > 0 => dims.push(*value as usize),
                        _ => {
                            self.diagnostics.push(
                                Diagnostic::error("E0502", "tensor dimensions must be positive integer literals")
                                    .label(arg.span(), "expected e.g. `2` here")
                                    .help("dimensions are checked at compile time, so they must be literals"),
                            );
                            dims.push(1);
                        }
                    }
                }
                let last = arg_tys.last().unwrap();
                self.unify(last, &Ty::Float, span, "tensor fill value");
                Ty::Tensor(dims)
            }
            "tensor_add" => {
                if arg_tys.len() != 2 {
                    return self.arity_error(span, 2, arg_tys.len());
                }
                match (&arg_tys[0], &arg_tys[1]) {
                    (Ty::Tensor(a), Ty::Tensor(b)) => {
                        if a != b {
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0501",
                                    format!(
                                        "tensor shape mismatch: {} vs {}",
                                        Ty::Tensor(a.clone()).display(),
                                        Ty::Tensor(b.clone()).display()
                                    ),
                                )
                                .label(span, "shapes must match exactly"),
                            );
                            Ty::Error
                        } else {
                            Ty::Tensor(a.clone())
                        }
                    }
                    (a, b) => {
                        self.diagnostics.push(
                            Diagnostic::error("E0301", "tensor_add expects two tensors").label(
                                span,
                                format!("found `{}` and `{}`", a.display(), b.display()),
                            ),
                        );
                        Ty::Error
                    }
                }
            }
            "tensor_sum" | "tensor_shape" => {
                if arg_tys.len() != 1 {
                    return self.arity_error(span, 1, arg_tys.len());
                }
                match &arg_tys[0] {
                    Ty::Tensor(_) if name == "tensor_sum" => Ty::Float,
                    Ty::Tensor(_) => Ty::Str,
                    other => {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0301",
                                format!("expected a tensor, found `{}`", other.display()),
                            )
                            .label(span, "this builtin takes a tensor"),
                        );
                        Ty::Error
                    }
                }
            }
            _ => match self.signatures.get(&name).cloned() {
                Some(signature) => {
                    if signature.params.len() != arg_tys.len() {
                        return self.arity_error(span, signature.params.len(), arg_tys.len());
                    }
                    for (actual, expected) in arg_tys.iter().zip(&signature.params) {
                        self.unify(actual, expected, span, "function argument");
                    }
                    for effect in &signature.effects {
                        self.require_effect(*effect, span);
                    }
                    signature.ret
                }
                None => {
                    self.diagnostics.push(
                        Diagnostic::error("E0303", format!("unknown function `{}`", name))
                            .label(callee.span(), "declare it with `fn` or use a builtin"),
                    );
                    Ty::Error
                }
            },
        }
    }

    fn arity_error(&mut self, span: Span, expected: usize, found: usize) -> Ty {
        self.diagnostics.push(
            Diagnostic::error(
                "E0304",
                format!("expected {} argument(s), found {}", expected, found),
            )
            .label(span, "wrong number of arguments"),
        );
        Ty::Error
    }

    fn agent_scope_error(&mut self, span: Span) {
        self.diagnostics.push(
            Diagnostic::error(
                "E0403",
                "`ask`, `ask_as`, `ask_tool`, and `emit` require an agent block",
            )
            .label(span, "wrap this call in `agent \"name\" { ... }`"),
        );
    }

    fn require_effect(&mut self, effect: Effect, span: Span) {
        self.used_effects.insert(effect);
        if !self.in_agent && effect == Effect::Agent {
            self.agent_scope_error(span);
        }
    }

    fn unify(&mut self, a: &Ty, b: &Ty, span: Span, context: &str) -> bool {
        let a = self.resolve(a);
        let b = self.resolve(b);
        if a == Ty::Error || b == Ty::Error {
            return true;
        }
        if a == b {
            return true;
        }
        match (&a, &b) {
            (Ty::Var(id), other) | (other, Ty::Var(id)) => {
                self.subst.insert(*id, other.clone());
                true
            }
            (Ty::Tensor(x), Ty::Tensor(y)) => {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0501",
                        format!("tensor shape mismatch: {} vs {}", a.display(), b.display()),
                    )
                    .label(span, context),
                );
                let _ = (x, y);
                false
            }
            _ => {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0301",
                        format!(
                            "type mismatch: expected `{}`, found `{}`",
                            b.display(),
                            a.display()
                        ),
                    )
                    .label(span, context),
                );
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_source(source: &str) -> DiagnosticBag {
        let (tokens, lex_errors) = fi_lexer::tokenize(source);
        let (program, parse_errors) = fi_parser::parse(tokens);
        let mut errors = lex_errors;
        errors.extend(parse_errors);
        if !errors.has_errors() {
            errors.extend(check(&program));
        }
        errors
    }

    #[test]
    fn accepts_valid_program() {
        let errors = check_source("fn main() -> int { let x: int = 1 + 2; x }");
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
    }

    #[test]
    fn rejects_mixed_numeric_types() {
        let errors = check_source("fn main() -> int { 1 + 2.0 }");
        assert!(errors.has_errors());
        assert!(errors.render_all("", "t.fi").contains("E0301"));
    }

    #[test]
    fn requires_effect_declaration() {
        let errors = check_source("fn main() -> unit { print(1); }");
        let rendered = errors.render_all("", "t.fi");
        assert!(rendered.contains("E0401"), "{}", rendered);
    }

    #[test]
    fn checks_tensor_shapes() {
        let errors = check_source(
            "fn main() -> float { let a: tensor[2, 2] = tensor_fill(2, 2, 1.0); let b: tensor[2, 3] = tensor_fill(2, 3, 2.0); tensor_sum(tensor_add(a, b)) }",
        );
        assert!(errors.render_all("", "t.fi").contains("E0501"));
    }

    #[test]
    fn requires_agent_scope() {
        let errors = check_source("fn main() -> unit effects agent { let s: str = ask(\"q\"); }");
        assert!(errors.render_all("", "t.fi").contains("E0403"));
    }

    #[test]
    fn requires_boolean_validation_conditions() {
        let errors = check_source("fn main() -> int { assert 1; 0 }");
        assert!(errors.render_all("", "t.fi").contains("E0301"));
    }

    #[test]
    fn checks_ask_constraints() {
        let errors = check_source(
            "fn main() -> unit effects agent { agent \"a\" { let s: str = ask(\"q\", choices(\"yes\", \"no\"), max_tokens(2), stop_at(\".\")); emit(s); } }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
    }

    #[test]
    fn checks_regex_and_decoder_constraints() {
        let errors = check_source(
            "fn main() -> unit effects agent { agent \"a\" { let code: str = ask(\"code\", choices(\"A1\", \"B2\"), regex(\"[A-Z][0-9]\"), decoder(\"beam\", 2)); emit(code); } }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
    }

    #[test]
    fn rejects_non_constraint_ask_argument() {
        let errors = check_source("fn main() -> unit effects agent { agent \"a\" { let s: str = ask(\"q\", 42); emit(s); } }");
        assert!(errors.render_all("", "t.fi").contains("E0301"));
    }

    #[test]
    fn checks_prompt_declaration_and_chain() {
        let source = "prompt Greet(name: str) -> str { \"Hello, \" + name } fn main() -> unit effects agent { agent \"a\" { let message: str = Greet(\"Fi\"); let answer: str = chain \"flow\" { ask(\"q\", choices(\"yes\")) }; emit(message); emit(answer); } }";
        let errors = check_source(source);
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
    }

    #[test]
    fn accepts_test_blocks() {
        let errors = check_source("test \"ok\" { @@assert 1 == 1, \"math\"; }");
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
    }

    #[test]
    fn accepts_optimize_blocks() {
        let source = "prompt Greet(name: str) -> str { \"Hello, \" + name } test \"greeting\" { @@assert Greet(\"Fi\") == \"Hello, Fi\", \"greeting\"; } optimize \"best\" { prompt Greet; candidates \"Hello, \", \"Hi, \"; metrics \"greeting\"; }";
        let errors = check_source(source);
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
    }

    #[test]
    fn rejects_unknown_optimize_metric() {
        let source = "prompt Greet(name: str) -> str { \"Hello\" } optimize \"best\" { prompt Greet; candidates \"Hello\"; metrics \"missing\"; }";
        let errors = check_source(source);
        assert!(errors.render_all("", "t.fi").contains("E0311"));
    }

    #[test]
    fn rejects_duplicate_test_names() {
        let errors =
            check_source("test \"dup\" { @@assert true; } test \"dup\" { @@assert true; }");
        assert!(errors.render_all("", "t.fi").contains("E0601"));
    }

    #[test]
    fn accepts_typed_structured_outputs() {
        let errors = check_source(
            "record Person { name: str, age: int, } fn run() -> unit effects agent { agent \"a\" { let p: Person = ask_as(\"q\", schema(\"Person\")); emit(p.name); } }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
    }

    #[test]
    fn rejects_unknown_field() {
        let errors = check_source(
            "record Person { name: str, } fn run() -> str effects agent { agent \"a\" { let p: Person = ask_as(\"q\", schema(\"Person\")); p.age } }",
        );
        assert!(errors.render_all("", "t.fi").contains("E0309"));
    }

    #[test]
    fn requires_agent_scope_for_ask_as() {
        let errors = check_source(
            "record Person { name: str, } fn run() -> unit effects agent { let p: Person = ask_as(\"q\", schema(\"Person\")); }",
        );
        assert!(errors.render_all("", "t.fi").contains("E0403"));
    }

    #[test]
    fn accepts_typed_tool_calls() {
        let source = "tool Search(query: str) -> str { \"result \" + query } tool Lookup(term: str) -> str { \"lookup \" + term } fn run() -> unit effects agent { agent \"a\" { let answer: str = ask_tool(\"q\", tools(Search, Lookup)); emit(answer); } }";
        let errors = check_source(source);
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
    }

    #[test]
    fn rejects_mixed_tool_return_types() {
        let source = "tool Search(query: str) -> str { query } tool Count(term: str) -> int { 1 } fn run() -> unit effects agent { agent \"a\" { let answer: str = ask_tool(\"q\", tools(Search, Count)); emit(answer); } }";
        let errors = check_source(source);
        assert!(errors.render_all("", "t.fi").contains("E0312"));
    }

    #[test]
    fn rejects_unknown_tool() {
        let source = "fn run() -> unit effects agent { agent \"a\" { let answer: str = ask_tool(\"q\", tools(Missing)); emit(answer); } }";
        let errors = check_source(source);
        assert!(errors.render_all("", "t.fi").contains("E0312"));
    }

    #[test]
    fn requires_agent_scope_for_ask_tool() {
        let source = "tool Search(query: str) -> str { query } fn run() -> unit effects agent { let answer: str = ask_tool(\"q\", tools(Search)); }";
        let errors = check_source(source);
        assert!(errors.render_all("", "t.fi").contains("E0403"));
    }

    #[test]
    fn rejects_impure_tool_body() {
        let errors = check_source("tool Search(query: str) -> str { print(query); query }");
        assert!(errors.render_all("", "t.fi").contains("E0406"));
    }

    #[test]
    fn rejects_non_primitive_tool_parameter() {
        let errors = check_source("tool Search(query: tensor[2]) -> str { \"x\" }");
        assert!(errors.render_all("", "t.fi").contains("E0312"));
    }

    #[test]
    fn rejects_duplicate_tool_in_set() {
        let source = "tool Search(query: str) -> str { query } fn run() -> unit effects agent { agent \"a\" { let answer: str = ask_tool(\"q\", tools(Search, Search)); } }";
        let errors = check_source(source);
        assert!(errors.render_all("", "t.fi").contains("E0312"));
    }
}
