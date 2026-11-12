//! `WholeRows<A: UnitWindowed>` (KPIR-index layout, App. B "whole rows"): every window of the inner adapter lies
//! in one row of the matrix, so the query is the unit vector of that row.
//!
//! A row *owns* `stride` consecutive cells and repeats the next `d - 1 + slack`, so a row has
//! `L = stride + d - 1 + slack` lanes; row `r` holds the cells `[r * stride, r * stride + L)`, zero past `N`.
use crate::reduction::slots;
use keyword_pir_core::*;

/// How the rows are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowShape {
    /// KPIR-index: `rows = ceil_sqrt(N * w)`, `stride = max(ceil(N / rows), d)`, all rows kept.
    Kpir,
    /// The same stride, but only the rows that are needed: `rows = floor((N - d) / stride) + 1`.
    Tight,
    /// Given rows and stride.
    Explicit {
        /// Rows.
        rows: u32,
        /// Cells a row owns.
        stride: u32,
    },
}

/// `Public` of [`WholeRows`]: the layout, checked in `decode` (rule R1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeRowsPublic<P> {
    /// Cells a row owns.
    pub stride: u32,
    /// Rows.
    pub rows: u32,
    /// Extra repeated cells beyond `d - 1`.
    pub slack: u32,
    /// The inner `Public`.
    pub inner: P,
}

impl<P: Wire> Wire for WholeRowsPublic<P> {
    fn payload_len(&self) -> usize {
        12 + self.inner.payload_len()
    }
    fn encoded_len(&self) -> usize {
        12 + self.inner.encoded_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        self.stride.encode_into(out);
        self.rows.encode_into(out);
        self.slack.encode_into(out);
        self.inner.encode_into(out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(WholeRowsPublic {
            stride: u32::decode(input)?,
            rows: u32::decode(input)?,
            slack: u32::decode(input)?,
            inner: P::decode(input)?,
        })
    }
}

/// The compiler `WholeRows`.
#[derive(Clone, Debug)]
pub struct WholeRows<A> {
    inner: A,
    shape: RowShape,
    slack: u32,
}

fn ceil_sqrt(x: u128) -> u128 {
    let mut r = (x as f64).sqrt() as u128;
    while r * r < x {
        r += 1;
    }
    while r > 0 && (r - 1) * (r - 1) >= x {
        r -= 1;
    }
    r
}

impl<A: UnitWindowed> WholeRows<A> {
    /// Wrap a unit-windowed adapter; `slack` is the repeat beyond `d - 1` (the expression default is 1 for
    /// `Kpir`, which reproduces the baseline's `2 eps + 3` repeated cells, and 0 for `Tight`, D46).
    /// `WholeRows::new(bff, ..)` does not compile: a BFF has `tau > 1`.
    pub fn new(inner: A, shape: RowShape, slack: u32) -> Result<Self> {
        if let RowShape::Explicit { rows, stride } = shape {
            if rows == 0 || stride == 0 {
                return Err(Error::invalid("WholeRows needs rows >= 1 and stride >= 1"));
            }
        }
        Ok(WholeRows {
            inner,
            shape,
            slack,
        })
    }

    /// The wrapped adapter.
    pub fn inner(&self) -> &A {
        &self.inner
    }

    /// `(rows, stride)` for an array of `n` cells, window `d` and cell width `w`.
    pub fn layout(&self, n: u64, d: u32, w: u32) -> Result<(u32, u32)> {
        if n < u64::from(d) || d == 0 {
            return Err(Error::invalid("WholeRows needs N >= d"));
        }
        // `n` comes from a `Public` in `decode`, so no product of it may overflow (u64::MAX - 2 cells is a valid
        // wire value for some adapters).
        let cover = |rows: u64, stride: u64| {
            rows.checked_mul(stride)
                .and_then(|x| x.checked_add(u64::from(self.slack)))
                .is_some_and(|c| c > n - u64::from(d))
        };
        let kpir = || -> (u64, u64) {
            let rows =
                u64::try_from(ceil_sqrt(u128::from(n) * u128::from(w)).max(1)).unwrap_or(u64::MAX);
            (rows, n.div_ceil(rows).max(u64::from(d)))
        };
        let (rows, stride) = match self.shape {
            RowShape::Kpir => kpir(),
            RowShape::Tight => {
                let (_, stride) = kpir();
                ((n - u64::from(d)) / stride + 1, stride)
            }
            RowShape::Explicit { rows, stride } => (u64::from(rows), u64::from(stride)),
        };
        if !cover(rows, stride) {
            return Err(Error::invalid("the rows do not cover every window"));
        }
        match (u32::try_from(rows), u32::try_from(stride)) {
            (Ok(r), Ok(s)) => Ok((r, s)),
            _ => Err(Error::invalid("WholeRows layout exceeds u32")),
        }
    }

    /// Lanes per row.
    fn lanes(stride: u32, d: u32, slack: u32) -> Option<u32> {
        u32::try_from(u64::from(stride) + u64::from(d).saturating_sub(1) + u64::from(slack)).ok()
    }

    /// The row of a key's window: the row of its first probe; `u32::MAX` (a row no PIR has) if there is none.
    fn row_of(pp: &WholeRowsPublic<A::Public>, probes: &[Probe]) -> u32 {
        let Some(first) = probes.iter().map(|p| p.pos).min() else {
            return u32::MAX;
        };
        if first == u64::MAX || pp.stride == 0 || pp.rows == 0 {
            return u32::MAX;
        }
        let r = (first / u64::from(pp.stride)).min(u64::from(pp.rows) - 1);
        u32::try_from(r).unwrap_or(u32::MAX)
    }

    fn describe(&self) -> String {
        let shape = match self.shape {
            RowShape::Kpir => "kpir".to_string(),
            RowShape::Tight => "tight".to_string(),
            RowShape::Explicit { rows, stride } => format!("explicit;{rows};{stride}"),
        };
        format!("wholerows{{shape={shape};slack={}}}", self.slack)
    }
}

impl<A: UnitWindowed> LinearAdapter for WholeRows<A> {
    type Public = WholeRowsPublic<A::Public>;
    type Private = A::Private;

    fn name(&self) -> String {
        format!("{}({})", self.describe(), self.inner.name())
    }

    fn fingerprint_bits(&self) -> u32 {
        self.inner.fingerprint_bits()
    }

    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.inner.cell_width(codec)
    }

    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<LinearEncoded<Self>> {
        let e = self.inner.encode(kv, codec, ctx)?;
        let win = self.inner.window(&e.public);
        if win.tau != 1 {
            return Err(Error::invariant(
                "WholeRows needs tau = 1 (UnitWindowed lied)",
            ));
        }
        let mut parts = e.db.into_parts();
        let (Some(src), true) = (parts.pop(), parts.is_empty()) else {
            return Err(Error::invariant("WholeRows needs a single-part adapter"));
        };
        let n = src.len();
        let w = src.width();
        let (rows, stride) = self.layout(n, win.d, w)?;
        let lanes = Self::lanes(stride, win.d, self.slack)
            .ok_or_else(|| Error::invalid("too many lanes"))?;
        // `u32` words live at once: the source cells (`n * w` `u16` elements, still held while the matrix is
        // filled) and the matrix (`rows * lanes * w` `u16` elements), two elements per word.
        let matrix_elems = u128::from(rows) * u128::from(lanes) * u128::from(w);
        let source_elems = u128::from(n) * u128::from(w);
        let words = (matrix_elems + source_elems).div_ceil(2);
        ctx.limits().check(
            "whole rows matrix",
            u64::try_from(words).unwrap_or(u64::MAX),
        )?;
        let mut m = CellMatrix::zeros(src.space(), rows, lanes, w)?;
        let wz = w as usize;
        for r in 0..rows {
            for q in 0..lanes {
                let i = u64::from(r) * u64::from(stride) + u64::from(q);
                if let Some(cell) = src.cell(i) {
                    if let Some(mut lane) = m.lane_mut(q) {
                        lane.row_mut(r as usize)[..wz].copy_from_slice(cell);
                    }
                }
            }
        }
        Ok(LinearEncoded {
            db: m,
            public: WholeRowsPublic {
                stride,
                rows,
                slack: self.slack,
                inner: e.public,
            },
            private: e.private,
            report: e.report,
        })
    }

    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        self.inner.codec(&pp.inner)
    }

    fn geometry(&self, pp: &Self::Public) -> LinearGeometry {
        let d = self.inner.window(&pp.inner).d;
        LinearGeometry {
            rows: pp.rows,
            lanes: Self::lanes(pp.stride, d, pp.slack).unwrap_or(0),
            cell_width: self.inner.geometry(&pp.inner).cell_width,
        }
    }

    fn locate(&self, pp: &Self::Public, key: &[u8]) -> QueryVector {
        let mut probes = Vec::new();
        self.inner.locate(&pp.inner, key, &mut probes);
        QueryVector::Unit(Self::row_of(pp, &probes))
    }

    fn decode(&self, pp: &Self::Public, key: &[u8], y: &[u16]) -> Option<Vec<u8>> {
        // R1: the layout in pp must be the one this configuration produces for the stored array.
        let geo = self.inner.geometry(&pp.inner);
        let win = self.inner.window(&pp.inner);
        let (rows, stride) = self.layout(geo.total_cells(), win.d, geo.cell_width).ok()?;
        if (rows, stride, self.slack) != (pp.rows, pp.stride, pp.slack) || win.tau != 1 {
            return None;
        }
        let lanes = u64::from(Self::lanes(stride, win.d, pp.slack)?);
        let w = geo.cell_width as usize;
        if u64::try_from(y.len()).ok() != lanes.checked_mul(w as u64) {
            return None;
        }
        let mut probes = Vec::new();
        self.inner.locate(&pp.inner, key, &mut probes);
        let r = Self::row_of(pp, &probes);
        let base = u64::from(r) * u64::from(stride);
        let cells: Option<Vec<&[u16]>> = probes
            .iter()
            .map(|p| {
                let q = usize::try_from(p.pos.checked_sub(base)?).ok()?;
                let lo = q.checked_mul(w)?;
                y.get(lo..lo.checked_add(w)?).filter(|_| (q as u64) < lanes)
            })
            .collect();
        self.inner.decode(&pp.inner, key, &cells?)
    }

    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.inner.bounds(&pp.inner)
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
        let p = self.inner.plan(shape, codec);
        let n = p.parts.iter().fold(0u64, |a, &x| a.saturating_add(x));
        // An unbuildable layout (N < d, rows that miss a window, a u32 overflow) is an empty
        // shape, `rows = 0` and `lanes = 0`, which every PIR's `plan_matrix` refuses, so the
        // keyword-level plan fails exactly where `encode` does instead of showing a plausible
        // shape.
        let (rows, lanes) = match self.layout(n, p.d, p.cell_width) {
            Ok((rows, stride)) => (rows, Self::lanes(stride, p.d, self.slack).unwrap_or(0)),
            Err(_) => (0, 0),
        };
        LinearPlan {
            rows,
            lanes,
            cell_width: p.cell_width,
            expansion: slots(rows, lanes, p.cell_width, codec) / shape.m.max(1) as f64,
            bounds: p.bounds,
            seed_bytes: p.seed_bytes + 12,
            map_bytes: p.map_bytes,
            aux_bytes: p.aux_bytes,
            basis: p.basis,
        }
    }
}
