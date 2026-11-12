//! Proposition 4 (`prop:rect`, "One query reads a rectangle"): if a key decodes from the plain sum of the cells at a
//! set `P` of (row, lane) positions of `DB in Z_p^{rho x L w}`, and the client can compute that sum from `x . DB` for
//! one vector `x in Z_p^rho` and every `DB`, then `P = R x M` for a set `R` of rows and a set `M` of lanes.
//!
//! The statement is about every `DB`, so no code of this repository is under test: it is checked here by
//! brute force on tiny shapes (`rho, L <= 3`, `w = 1`, `p in {2, 4}`, so a field and a ring that is not one). For every
//! `x` and every position set `P` the test decides "the sum over `P` is a function of `x . DB`" by its exact
//! characterisation: the map `DB -> sum_P DB` is additive, so such a function exists iff the sum over `P` is zero on
//! every `DB` with `x . DB = 0` (two arrays with the same `x . DB` differ by such an array). It enumerates every
//! `DB` of the kernel; it does not use the paper's proof.
//!
//! What it checks: (1) readable implies a rectangle whose rows all have `x_r != 0` (the first two steps of the
//! proof); (2) conversely every rectangle is readable, with a one in `x` at each row of `R` (the paper's
//! construction); (3) the three probes of a Bff key in three rows and three lanes (Figure 4(a)) are readable for no
//! `x`; (4) "same lane" is not the condition: a 2 x 2 rectangle is readable. What it does not check: shapes beyond
//! `3 x 3`, `w > 1`, `p > 4`, or any query encoding (the hint `A . DB` is outside the statement, as the paper says).
//! Cells are written `r * lanes + mu`; a position set is a bit mask over them.
use keyword_pir_core::PlainSpace;

/// A shape `rho x lanes` over `Z_p`, `p = 2^kappa` (`PlainSpace` is the repository's only plaintext space).
#[derive(Clone, Copy)]
struct Shape {
    rho: usize,
    lanes: usize,
    p: u32,
}

impl Shape {
    fn new(rho: usize, lanes: usize, kappa: u32) -> Self {
        Self {
            rho,
            lanes,
            p: PlainSpace::pow2(kappa).unwrap().modulus(),
        }
    }

    fn cells(self) -> usize {
        self.rho * self.lanes
    }
}

/// Every `x in Z_p^rho`.
fn all_x(s: Shape) -> Vec<Vec<u32>> {
    let mut out = vec![vec![]];
    for _ in 0..s.rho {
        out = out
            .into_iter()
            .flat_map(|v| {
                (0..s.p).map(move |c| {
                    let mut w = v.clone();
                    w.push(c);
                    w
                })
            })
            .collect();
    }
    out
}

/// `readable[P]` for every position set `P` (a bit mask over the `rho * lanes` cells): whether the sum over `P` is
/// zero on every `DB` with `x . DB = 0`.
fn readable(s: Shape, x: &[u32]) -> Vec<bool> {
    let n = s.cells();
    let mut readable = vec![true; 1 << n];
    let mut db = vec![0u32; n];
    let mut sums = vec![0u32; 1 << n];
    loop {
        // x . DB = 0 on every lane?
        let in_kernel = (0..s.lanes)
            .all(|mu| (0..s.rho).map(|r| x[r] * db[r * s.lanes + mu]).sum::<u32>() % s.p == 0);
        if in_kernel {
            // the sum over every position set, by the lowest set cell
            for mask in 1..1usize << n {
                let low = mask & mask.wrapping_neg();
                sums[mask] = (sums[mask ^ low] + db[low.trailing_zeros() as usize]) % s.p;
                if sums[mask] != 0 {
                    readable[mask] = false;
                }
            }
        }
        // next DB (odometer over Z_p^n)
        let mut i = 0;
        while i < n {
            db[i] += 1;
            if db[i] < s.p {
                break;
            }
            db[i] = 0;
            i += 1;
        }
        if i == n {
            return readable;
        }
    }
}

/// The rows and the lanes (as masks) of the cells of `mask`.
fn rows_lanes(s: Shape, mask: usize) -> (usize, usize) {
    let (mut rows, mut lanes) = (0, 0);
    for c in (0..s.cells()).filter(|c| (mask >> c) & 1 == 1) {
        rows |= 1 << (c / s.lanes);
        lanes |= 1 << (c % s.lanes);
    }
    (rows, lanes)
}

/// The cells `R x M` as a mask.
fn product(s: Shape, rows: usize, lanes: usize) -> usize {
    let mut mask = 0;
    for r in (0..s.rho).filter(|r| (rows >> r) & 1 == 1) {
        for mu in (0..s.lanes).filter(|mu| (lanes >> mu) & 1 == 1) {
            mask |= 1 << (r * s.lanes + mu);
        }
    }
    mask
}

fn is_rectangle(s: Shape, mask: usize) -> bool {
    let (rows, lanes) = rows_lanes(s, mask);
    product(s, rows, lanes) == mask
}

fn shapes() -> Vec<Shape> {
    let mut v = vec![];
    for kappa in [1, 2] {
        for rho in 1..=3 {
            for lanes in 1..=3 {
                v.push(Shape::new(rho, lanes, kappa));
            }
        }
    }
    v
}

/// (1) Whatever `x` reads is a rectangle, and every row of it has a non-zero weight.
#[test]
fn what_one_query_reads_is_a_rectangle() {
    let mut reads = 0u64;
    for s in shapes() {
        for x in all_x(s) {
            let table = readable(s, &x);
            for mask in (1..1usize << s.cells()).filter(|m| table[*m]) {
                reads += 1;
                assert!(
                    is_rectangle(s, mask),
                    "rho {} lanes {} p {} x {x:?}: readable set {mask:#b} is not a rectangle",
                    s.rho,
                    s.lanes,
                    s.p
                );
                let (rows, _) = rows_lanes(s, mask);
                assert!(
                    (0..s.rho).all(|r| (rows >> r) & 1 == 0 || x[r] != 0),
                    "rho {} lanes {} p {} x {x:?}: readable set {mask:#b} has a row with weight 0",
                    s.rho,
                    s.lanes,
                    s.p
                );
            }
        }
    }
    // not vacuous: single cells, rows, lanes and rectangles are read
    assert!(reads > 100, "only {reads} readable (x, P) pairs");
}

/// (2) Conversely every rectangle is readable: a one in `x` at each row of `R` and the sum over the lanes of `M`.
#[test]
fn every_rectangle_is_readable() {
    for s in shapes() {
        for rows in 1..1usize << s.rho {
            let x: Vec<u32> = (0..s.rho)
                .map(|r| u32::from((rows >> r) & 1 == 1))
                .collect();
            let table = readable(s, &x);
            for lanes in 1..1usize << s.lanes {
                assert!(
                    table[product(s, rows, lanes)],
                    "rho {} lanes {} p {}: rows {rows:#b} x lanes {lanes:#b} is not readable by the indicator of R",
                    s.rho,
                    s.lanes,
                    s.p
                );
            }
        }
    }
}

/// (3) The three probes of a key in three rows and three lanes (Figure 4(a), `fig:lanes`): no `x` reads their sum.
/// The same holds for any two cells in different rows and lanes.
#[test]
fn probes_in_distinct_rows_and_lanes_are_never_readable() {
    for kappa in [1, 2] {
        let s = Shape::new(3, 3, kappa);
        let diagonal = (0..3).fold(0, |m, i| m | (1 << (i * 3 + i)));
        let two = 1 | (1 << (3 + 1)); // (0, 0) and (1, 1)
        for x in all_x(s) {
            let table = readable(s, &x);
            assert!(!table[diagonal], "p {} x {x:?} reads the diagonal", s.p);
            assert!(!table[two], "p {} x {x:?} reads two cells", s.p);
        }
    }
}

/// (4) The condition is "rectangle", not "one lane": a 2 x 2 rectangle is read by one query, so a decoder that
/// requires all probes in one lane would refuse a readable key. Replacing `is_rectangle` by "within one lane" makes
/// test (1) fail, which this asserts directly on the readable sets.
#[test]
fn same_lane_is_not_the_condition() {
    let s = Shape::new(2, 2, 2);
    let table = readable(s, &[1, 1]);
    let square = product(s, 0b11, 0b11);
    assert!(table[square]);
    let one_lane = |mask: usize| rows_lanes(s, mask).1.count_ones() == 1;
    assert!(!one_lane(square));
    // some readable set is outside "one lane", so "one lane" is strictly stronger than the proposition's condition
    assert!((1..1usize << s.cells()).any(|m| table[m] && !one_lane(m)));
}
