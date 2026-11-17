//! `compose_costs`: the paper's cost columns as a [`CostReport`]. All byte columns are
//! payload bytes (D51). "Answer runs k times, each on a database of N cells": `answer_cells` is the sum of the
//! cells the runs process, padding included.
use crate::inputs::{AdapterInputs, ComponentInputs};
use keyword_pir_core::*;

/// Bytes the reductions add to `Public` next to the adapter and the PIR: the store size `m`.
pub const PUBLIC_EXTRA_BYTES: u64 = 8;

/// Compose the cost columns of a construction instance from its component values.
pub fn compose_costs(i: &ComponentInputs) -> Result<CostReport> {
    let (d, n_cells, rho, lanes, expansion, seed, map, aux) = match &i.adapter {
        AdapterInputs::Probe(p) => (
            p.d,
            p.parts.iter().fold(0u64, |a, &x| a.saturating_add(x)),
            None,
            None,
            p.expansion,
            p.seed_bytes,
            p.map_bytes,
            p.aux_bytes,
        ),
        AdapterInputs::Linear(p) => (
            1,
            u64::from(p.rows) * u64::from(p.lanes),
            Some(p.rows),
            Some(p.lanes),
            p.expansion,
            p.seed_bytes,
            p.map_bytes,
            p.aux_bytes,
        ),
    };
    let sum =
        |f: &dyn Fn(&Plan) -> u64| i.instances.iter().fold(0u64, |a, p| a.saturating_add(f(p)));
    let first = i
        .instances
        .first()
        .ok_or(Error::invariant("a construction needs a PIR instance"))?;
    let one = |what: &'static str| {
        if i.instances.len() == 1 {
            Ok(())
        } else {
            Err(Error::invariant(what))
        }
    };
    let many = |what: &'static str| {
        if i.instances.len() == d as usize {
            Ok(())
        } else {
            Err(Error::invariant(what))
        }
    };
    let dd = u64::from(d);
    let (queries, answers, query_bytes, answer_bytes, hint, public, key, storage, cells, extra);
    let upload;
    match i.kind {
        ConstructionKind::Generic => {
            one("Sigma_gen runs one PIR instance")?;
            queries = d;
            answers = d;
            query_bytes = dd.saturating_mul(first.sizes.query);
            answer_bytes = dd.saturating_mul(first.sizes.answer);
            hint = first.sizes.hint;
            public = first.sizes.public.saturating_sub(first.sizes.hint);
            key = first.sizes.client_resident;
            storage = first.sizes.server_resident;
            upload = first.sizes.upload;
            cells = dd.saturating_mul(first.work.cells_processed);
            extra = 0;
        }
        ConstructionKind::Partite | ConstructionKind::Homomorphic => {
            many("Sigma_part and Sigma_hom run d PIR instances")?;
            queries = d;
            query_bytes = sum(&|p| p.sizes.query);
            hint = sum(&|p| p.sizes.hint);
            public = sum(&|p| p.sizes.public.saturating_sub(p.sizes.hint));
            key = sum(&|p| p.sizes.client_resident);
            storage = sum(&|p| p.sizes.server_resident);
            upload = sum(&|p| p.sizes.upload);
            cells = sum(&|p| p.work.cells_processed);
            if i.kind == ConstructionKind::Partite {
                answers = d;
                answer_bytes = sum(&|p| p.sizes.answer);
                extra = 0;
            } else {
                // One merged answer: as large as the largest instance's, and the aggregation adds as many
                // columns as the widest instance has (equal for Frodo, where every instance answers alike).
                answers = 1;
                answer_bytes = i
                    .instances
                    .iter()
                    .map(|p| p.sizes.answer)
                    .max()
                    .unwrap_or(0);
                let omega = i
                    .instances
                    .iter()
                    .map(|p| p.arrangement.omega())
                    .max()
                    .unwrap_or(0);
                extra = dd.saturating_sub(1).saturating_mul(omega);
            }
        }
        ConstructionKind::Linear => {
            one("Sigma_lane runs one PIR instance")?;
            queries = 1;
            answers = 1;
            query_bytes = first.sizes.query;
            answer_bytes = first.sizes.answer;
            hint = first.sizes.hint;
            public = first.sizes.public.saturating_sub(first.sizes.hint);
            key = first.sizes.client_resident;
            storage = first.sizes.server_resident;
            upload = first.sizes.upload;
            cells = first.work.cells_processed;
            extra = 0;
        }
        _ => return Err(Error::unsupported("construction kind")),
    }
    let work_multiple = if n_cells == 0 {
        0.0
    } else {
        cells as f64 / n_cells as f64
    };
    Ok(CostReport {
        schema: 1,
        construction: i.kind,
        pir: i.pir.clone(),
        adapter: i.adapter_name.clone(),
        origin: i.origin,
        m: i.store.m,
        value_bytes: i.store.value_bytes,
        kappa: i.kappa,
        w: i.w,
        instances: u32::try_from(i.instances.len()).unwrap_or(u32::MAX),
        queries,
        answers,
        n_cells,
        expansion,
        rho,
        lanes,
        answer_cells: cells,
        work_multiple,
        server_extra_ops: extra,
        padding_cells: i.padding_cells,
        query_bytes,
        answer_bytes,
        hint_bytes: hint,
        pir_public_bytes: public,
        client_key_bytes: key,
        adapter_seed_bytes: seed + PUBLIC_EXTRA_BYTES,
        client_map_bytes: map,
        server_storage_bytes: storage.saturating_add(aux),
        upload_bytes: upload,
    })
}
