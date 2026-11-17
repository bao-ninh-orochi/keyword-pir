//! `explain`, `explain-expr` and `estimate`.
use crate::args::{EstimateArgs, EstimateFormat, ExplainExprArgs, TargetArgs};
use crate::fmtx;
use crate::matrix_cmds::cell_text;
use crate::target::{Target, flavor, parse_expr, resolve_target};
use crate::{CmdResult, Ctx, Failure, Output};
use keyword_pir_catalogue::matrix::construction_id;
use keyword_pir_catalogue::{assemble, build_pir, to_registry_expr};
use keyword_pir_core::{CostReport, KeywordPlan};
use keyword_pir_recipe::{AdapterExpr as RecipeExpr, Value as ExprValue};
use keyword_pir_registry::{AdapterDesc, AdapterShape, ExprNode, Registry};
use serde_json::{Map, Value, json};

/// `12345678` as `12,345,678`.
#[must_use]
pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn kb(b: u64) -> String {
    // Payload sizes are far below 2^53 bytes: the conversion is exact for printing.
    let x = b as f64;
    if b >= 1_000_000 {
        format!("{:.1} MB", x / 1e6)
    } else {
        format!("{:.1} kB", x / 1e3)
    }
}

/// An expression value as JSON (`fit_square(0.99)` is `{"fit_square": [0.99]}`).
pub fn value_json(v: &ExprValue) -> Value {
    match v {
        ExprValue::Int(i) => json!(i),
        ExprValue::Float(x) => json!(x),
        ExprValue::Bool(b) => json!(b),
        ExprValue::Str(s) | ExprValue::Ident(s) => json!(s),
        ExprValue::Hole => json!("?"),
        ExprValue::Auto => json!("auto"),
        ExprValue::Call(name, args) => {
            let mut m = Map::new();
            m.insert(
                name.clone(),
                Value::Array(args.iter().map(value_json).collect()),
            );
            Value::Object(m)
        }
    }
}

/// The nodes of an expression, innermost (the leaf) first.
fn nodes_inner_first(e: &ExprNode) -> Vec<&ExprNode> {
    let mut v = vec![e];
    let mut cur = e;
    while let Some(i) = &cur.inner {
        v.push(i);
        cur = i;
    }
    v.reverse();
    v
}

fn desc_json(d: &AdapterDesc, reg: &Registry) -> Value {
    // Under a lane compiler the leaf stands for its lane twin (D99), and the twin's facts apply.
    let leaf = reg.adapter(&d.root).map(|l| {
        if d.decode == keyword_pir_registry::DecodeKind::LaneSumPick {
            l.lane_twin.and_then(|t| reg.adapter(t)).unwrap_or(l)
        } else {
            l
        }
    });
    json!({
        "shape": fmtx::shape(d.shape),
        "caps": fmtx::adapter_caps(d.caps),
        "decode": fmtx::decode(d.decode),
        "probes": d.d,
        "tau": d.tau,
        "typical_e": leaf.map(|l| json!([l.typical_e.lo, l.typical_e.hi])),
        "pp_r": leaf.map(|l| fmtx::pp_r(l.pp_r)),
    })
}

/// The stages of an expression, leaf first: id, kind, shape in context, parameters.
fn chain_json(reg: &Registry, recipe: &RecipeExpr, expr: &ExprNode) -> Vec<Value> {
    let rnodes: Vec<&RecipeExpr> = {
        let mut v = recipe.nodes();
        v.reverse();
        v
    };
    let mut out = Vec::new();
    let regs = nodes_inner_first(expr);
    for (i, rn) in rnodes.iter().enumerate() {
        let id = rn.id();
        let kind = if rn.inner().is_some() {
            "compiler"
        } else {
            "leaf"
        };
        let shape = if let Some(c) = reg.compiler(id) {
            fmtx::shape(c.sig.output)
        } else {
            let parent_wants_lane = regs
                .get(i + 1)
                .and_then(|p| reg.compiler(&p.id))
                .is_some_and(|c| c.sig.input == AdapterShape::LaneStructure);
            match reg.adapter(id) {
                Some(a) if parent_wants_lane && a.lane_twin.is_some() => "lane-structure",
                Some(a) => fmtx::shape(a.shape),
                None => "?",
            }
        };
        let mut params = Map::new();
        for p in rn.params() {
            params.insert(p.name.clone(), value_json(&p.value));
        }
        out.push(json!({ "id": id, "kind": kind, "shape": shape, "params": params }));
    }
    out
}

/// `explain-expr`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn explain_expr(ctx: &Ctx, a: &ExplainExprArgs) -> CmdResult {
    if ctx.reg.pir(&a.pir).is_none() {
        return Err(Failure::usage(format!("unknown PIR `{}`", a.pir)));
    }
    let recipe = parse_expr(&a.expr, flavor(&a.pir))?;
    let holes = recipe.holes();
    let (expr, desc) = if holes.is_empty() {
        let expr = to_registry_expr(&recipe)?;
        match ctx.reg.resolve(&expr, a.m)? {
            Ok(d) => (Some(expr), Some(Ok(d))),
            Err((code, detail)) => (Some(expr), Some(Err((code, detail)))),
        }
    } else {
        (None, None)
    };
    let chain = expr
        .as_ref()
        .map(|e| chain_json(&ctx.reg, &recipe, e))
        .unwrap_or_default();
    if a.json {
        let desc_v = match &desc {
            Some(Ok(d)) => desc_json(d, &ctx.reg),
            Some(Err((code, detail))) => json!({ "refused": code.as_str(), "detail": detail }),
            None => Value::Null,
        };
        let v = json!({
            "canonical": recipe.to_string(),
            "chain": chain,
            "desc": desc_v,
            "holes": holes.iter().map(|(id, p)| json!({"id": id, "param": p})).collect::<Vec<_>>(),
        });
        return Ok(Output::ok(format!(
            "{}\n",
            serde_json::to_string_pretty(&v).unwrap_or_default()
        )));
    }
    let mut s = format!("{recipe}\n");
    for c in &chain {
        s.push_str(&format!(
            "  {:<10} {:<9} {}\n",
            c["id"].as_str().unwrap_or(""),
            c["kind"].as_str().unwrap_or(""),
            c["shape"].as_str().unwrap_or("")
        ));
    }
    match &desc {
        Some(Ok(d)) => {
            s.push_str(&format!(
                "value     {} adapter, decode {}, caps {}\n",
                fmtx::shape(d.shape),
                fmtx::decode(d.decode),
                fmtx::names(&fmtx::adapter_caps(d.caps))
            ));
            s.push_str(&format!(
                "facts     probes {}, tau {}\n",
                d.d.map_or("?".to_string(), |v| v.to_string()),
                d.tau.map_or("-".to_string(), |t| format!("{t:.0}")),
            ));
        }
        Some(Err((code, detail))) => s.push_str(&format!("refused   {code}: {detail}\n")),
        None => {
            for (id, p) in &holes {
                s.push_str(&format!(
                    "hole      {id}.{p} is `?` (sweepable by estimate, an error in run)\n"
                ));
            }
        }
    }
    Ok(Output::ok(s))
}

/// `explain`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn explain(ctx: &Ctx, a: &TargetArgs) -> CmdResult {
    let t = resolve_target(ctx, &a.target, &[])?;
    let reg = &ctx.reg;
    if !t.recipe_expr.holes().is_empty() {
        return Err(Failure::usage(
            "the expression has holes (`?`); give every parameter a value",
        ));
    }
    let mut s = format!("{}\n", t.label);
    if let Some(r) = &t.recipe {
        s.push_str(&format!("  recipe        {} ({})\n", r.title, r.paper));
        s.push_str(&format!("  hash          {}\n", r.hash()));
        if let Some(code) = &r.expect_failure {
            s.push_str(&format!("  documented    expected to fail with {code}\n"));
        }
    }
    if let Some(c) = reg.constructions().iter().find(|c| c.kind == t.kind) {
        s.push_str(&format!(
            "  construction  {} ({}): {}, {}; {}\n",
            construction_id(t.kind),
            c.meta.name,
            c.theorem,
            c.figure,
            c.meta.summary
        ));
    }
    if let Some(p) = reg.pir(&t.pir) {
        s.push_str(&format!(
            "  PIR           {} ({}), caps {}, serves {}\n",
            p.meta.id,
            p.meta.name,
            fmtx::names(&fmtx::pir_caps(p.caps)),
            fmtx::names(&fmtx::serves(p.serves)),
        ));
        if let Ok(pm) = t.pir_params.resolve(p.params) {
            s.push_str(&format!("                {pm}\n"));
        }
    }
    s.push_str(&format!("  adapter       {}\n", t.expr));
    let nodes = nodes_inner_first(&t.expr);
    for i in 0..nodes.len() {
        // The sub-expression from the leaf up to stage i.
        let mut sub = nodes[0].clone();
        for n in &nodes[1..=i] {
            sub = sub.wrap(&n.id, n.params.clone());
        }
        let line = match reg.resolve(&sub, t.store.m)? {
            Ok(d) => format!(
                "{} adapter, caps {}, probes {}",
                fmtx::shape(d.shape),
                fmtx::names(&fmtx::adapter_caps(d.caps)),
                d.d.map_or("?".to_string(), |v| v.to_string())
            ),
            Err((code, _)) => format!("refused: {code}"),
        };
        let entry = reg
            .adapter(&nodes[i].id)
            .map(|e| e.meta.summary)
            .or_else(|| reg.compiler(&nodes[i].id).map(|e| e.meta.summary))
            .unwrap_or("");
        s.push_str(&format!(
            "    stage {}  {}: {}\n        {}\n",
            i + 1,
            nodes[i].id,
            line,
            entry
        ));
    }
    let v = reg.evaluate(t.kind, &t.pir, &t.expr, t.store.m)?;
    s.push_str(&format!("  matrix cell   {}\n", cell_text(&v)));
    if !v.detail.is_empty() {
        s.push_str(&format!("                {}\n", v.detail));
    }
    s.push_str(
        "  costs         `keyword-pir estimate` plans the sizes, the work and the failure bounds\n",
    );
    Ok(Output::ok(s))
}

fn cost_json(c: &CostReport) -> Value {
    let mut v = json!({
        "construction": construction_id(c.construction), "pir": c.pir, "adapter": c.adapter,
        "m": c.m, "value_bytes": c.value_bytes, "kappa": c.kappa, "w": c.w, "instances": c.instances,
        "queries": c.queries, "answers": c.answers, "n_cells": c.n_cells, "expansion": c.expansion,
        "rho": c.rho, "lanes": c.lanes, "answer_cells": c.answer_cells, "work_multiple": c.work_multiple,
        "work_elements": c.work_elements(),
        "server_extra_ops": c.server_extra_ops, "padding_cells": c.padding_cells,
        "query_bytes": c.query_bytes, "answer_bytes": c.answer_bytes, "hint_bytes": c.hint_bytes,
        "pir_public_bytes": c.pir_public_bytes, "client_key_bytes": c.client_key_bytes,
        "adapter_seed_bytes": c.adapter_seed_bytes, "client_map_bytes": c.client_map_bytes,
        "server_storage_bytes": c.server_storage_bytes,
    });
    // Only a client-keyed PIR (`Caps::CLIENT_KEYS`, D144) has an upload; the other outputs stay as they were.
    if c.upload_bytes > 0 {
        v["upload_bytes"] = json!(c.upload_bytes);
    }
    v
}

fn estimate_table(t: &Target, p: &KeywordPlan) -> String {
    let c = &p.cost;
    let pir_params = t.pir_params.to_string();
    let pir = if pir_params.is_empty() {
        t.pir.clone()
    } else {
        format!("{}{{{pir_params}}}", t.pir)
    };
    let mut s = format!(
        "{} = {}( {}, {} )\n",
        t.label,
        construction_id(t.kind),
        pir,
        t.expr
    );
    s.push_str(&format!(
        "store m={}  value {} B  cell w={} (kappa={})      [plan; nothing is built]\n",
        group(c.m),
        c.value_bytes,
        c.w,
        c.kappa
    ));
    let mut row = |k: &str, v: String| s.push_str(&format!("  {k:<22}{v}\n"));
    row("expansion e", format!("{:.4}", c.expansion));
    if let (Some(rho), Some(l)) = (c.rho, c.lanes) {
        row(
            "matrix rho x omega",
            format!(
                "{} x {}   L={}",
                group(u64::from(rho)),
                group(u64::from(l) * u64::from(c.w)),
                l
            ),
        );
    }
    row(
        "work·q·a",
        format!(
            "{:.3}·{}·{}    Answer runs {} time(s); cells processed {}, database {} cells (padding {})",
            c.work_multiple,
            c.queries,
            c.answers,
            c.queries,
            group(c.answer_cells),
            group(c.n_cells),
            group(c.padding_cells)
        ),
    );
    if let Some(work) = c.work_elements() {
        row(
            "work (M elements)",
            format!(
                "{:.1}    elements of Z_p that Answer multiplies per keyword query (the paper's work column)",
                work / 1e6
            ),
        );
    }
    row(
        "payload",
        format!(
            "query {}  answer {}  hint {}",
            kb(c.query_bytes),
            kb(c.answer_bytes),
            kb(c.hint_bytes)
        ),
    );
    row(
        "client",
        format!(
            "map {}, pp_R seed {} B, PIR public {} B, client memory {} B",
            kb(c.client_map_bytes),
            c.adapter_seed_bytes,
            c.pir_public_bytes,
            c.client_key_bytes
        ),
    );
    row("server storage", kb(c.server_storage_bytes));
    if c.upload_bytes > 0 {
        row(
            "client key upload",
            format!("{} (once, at setup)", kb(c.upload_bytes)),
        );
    }
    let b = &p.bounds;
    row(
        "bounds",
        format!(
            "{}: delta <= 2^{:.2}   xi <= 2^{:.2}   eps <= {} x eps_pi   (d = {}, instances = {})",
            b.theorem,
            b.delta.total.log2(),
            b.xi.total.log2(),
            b.eps.instances,
            b.d,
            b.instances
        ),
    );
    for n in &p.notes {
        row("note", format!("[{:?}] {}", n.level, n.text));
    }
    s
}

fn estimate_csv(t: &Target, c: &CostReport) -> String {
    let cols = [
        "construction",
        "pir",
        "adapter",
        "m",
        "value_bytes",
        "kappa",
        "w",
        "n_cells",
        "expansion",
        "rho",
        "lanes",
        "queries",
        "answers",
        "answer_cells",
        "query_bytes",
        "answer_bytes",
        "hint_bytes",
        "client_map_bytes",
        "server_storage_bytes",
    ];
    let opt = |v: Option<u32>| v.map_or(String::new(), |x| x.to_string());
    let vals = [
        construction_id(t.kind).to_string(),
        c.pir.clone(),
        keyword_pir_recipe::result::csv_escape(&c.adapter),
        c.m.to_string(),
        c.value_bytes.to_string(),
        c.kappa.to_string(),
        c.w.to_string(),
        c.n_cells.to_string(),
        c.expansion.to_string(),
        opt(c.rho),
        opt(c.lanes),
        c.queries.to_string(),
        c.answers.to_string(),
        c.answer_cells.to_string(),
        c.query_bytes.to_string(),
        c.answer_bytes.to_string(),
        c.hint_bytes.to_string(),
        c.client_map_bytes.to_string(),
        c.server_storage_bytes.to_string(),
    ];
    format!("{}\n{}\n", cols.join(","), vals.join(","))
}

/// `estimate`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn estimate(ctx: &Ctx, a: &EstimateArgs) -> CmdResult {
    for (flag, on) in [
        ("--sweep", a.sweep.is_some()),
        ("--relative", a.relative),
        ("--fit", a.fit),
    ] {
        if on {
            return Err(Failure::usage(format!(
                "{flag} arrives with the estimator polish of F3; `estimate` plans one composition"
            )));
        }
    }
    let t = resolve_target(ctx, &a.target, &a.set)?;
    let holes = t.recipe_expr.holes();
    if !holes.is_empty() {
        let list: Vec<String> = holes.iter().map(|(id, p)| format!("{id}.{p}")).collect();
        return Err(Failure::usage(format!(
            "the expression has holes ({}); `--sweep` arrives with F3, so give each a value",
            list.join(", ")
        )));
    }
    if ctx.reg.pir(&t.pir).is_some_and(|p| p.build.is_none()) {
        return Err(Failure::usage(format!(
            "`{}` is a plan-only model: its keyword-level estimate arrives with F3 (`--relative`)",
            t.pir
        )));
    }
    let pir = build_pir(&ctx.reg, &t.pir, &t.pir_params)?;
    let k = assemble(&ctx.reg, t.kind, pir, &t.expr).map_err(|e| match e.code {
        // A refusal of the matrix: incompatible, with the way to read why.
        Some(_) => Failure::incompatible(format!(
            "{e}\n  see `keyword-pir why-not {} {} \"{}\"`",
            construction_id(t.kind),
            t.pir,
            t.expr
        )),
        // A bad parameter or a failed build: by the kind of the error (usage for a parameter).
        None => Failure::from(e.source),
    })?;
    let plan = k.plan(&t.store)?;
    let text = match a.format {
        EstimateFormat::Table => estimate_table(&t, &plan),
        EstimateFormat::Json => {
            let b = &plan.bounds;
            let v = json!({
                "target": t.label,
                "cost": cost_json(&plan.cost),
                "bounds": {
                    "theorem": b.theorem, "d": b.d, "instances": b.instances,
                    "log2_delta": b.delta.total.log2(), "log2_xi": b.xi.total.log2(),
                },
                "notes": plan.notes.iter().map(|n| n.text.clone()).collect::<Vec<_>>(),
                "plan_only": true,
            });
            format!("{}\n", serde_json::to_string_pretty(&v).unwrap_or_default())
        }
        EstimateFormat::Csv => estimate_csv(&t, &plan.cost),
    };
    Ok(Output::ok(text))
}
