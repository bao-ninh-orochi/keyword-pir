//! Closed forms of the sizes of one Spiral instance, and the cell layout.
//!
//! Everything here is a function of a [`SpiralConfig`] (the shape as built) and allocates nothing, so
//! `IndexPir::plan` and `plan_for` are analytic. Each size has a test that compares it with the vendored
//! parameter object or with the real buffer: `Params::{setup_bytes, query_bytes, response_bytes}` for the wire
//! sizes, the stored matrices for the resident ones.
//!
//! # Layout
//!
//! One Spiral item is `n^2 * d` coefficients (`d = 4096`, `params::LATTICE`) of `Z_p`. A cell of `w` elements sits at coefficients
//! `[slot * w, (slot + 1) * w)` of an item, and an item holds `Lambda = floor(n^2 * d / w)` cells side by
//! side. Cell `i` is item `i / Lambda`, slot `i % Lambda`: the arrangement `rows = items`, `lanes = Lambda`,
//! `width = w`.

use keyword_pir_core::{Error, Limits, MatrixShape, PlainSpace, Result};

use crate::params::{LATTICE, POLY_LEN, SpiralConfig};
use crate::spiral::arith::log2_ceil_usize;
use crate::spiral::params::MAX_Q2_BITS;

/// The ring modulus `q = 268369921 * 249561089` (about `2^56`): `params::LATTICE`.
pub const Q: u64 = LATTICE.modulus();

/// Bytes of a seed (`spiral/client.rs` `SEED_LENGTH`).
pub const SEED_BYTES: u64 = 32;

/// Bytes of a `u64` coefficient on the wire (native endianness: the crate builds on little-endian targets only).
const WORD: u64 = 8;

/// CRT moduli of `q`: an NTT polynomial is `2 * d` words.
const CRT: u64 = 2;

fn ring() -> u64 {
    POLY_LEN as u64
}

/// `g`, the rounds of coefficient expansion: `ceil(log2 max(2 dim0 - 1, 2 t_gsw nu2))`, `ceil(log2 dim0)` without a
/// fold dimension (`spiral/params.rs` `Params::g`).
#[must_use]
pub fn g(cfg: &SpiralConfig) -> usize {
    let dim0 = cfg.dim0 as usize;
    if cfg.nu2 == 0 {
        return log2_ceil_usize(dim0);
    }
    let right = 2 * cfg.t_gsw as usize * cfg.nu2 as usize;
    log2_ceil_usize(usize::max(2 * dim0 - 1, right))
}

/// `ceil(log2(t_gsw * nu2))`, the last expansion round of the fold bits (`Params::stop_round`).
#[must_use]
pub fn stop_round(cfg: &SpiralConfig) -> usize {
    log2_ceil_usize(cfg.t_gsw as usize * cfg.nu2 as usize)
}

/// Bytes of a query: a seed and one polynomial. Independent of everything but the ring (`Params::query_bytes`).
#[must_use]
pub const fn query_bytes() -> u64 {
    SEED_BYTES + POLY_LEN as u64 * WORD
}

/// Bytes of one encoded answer (`Params::response_bytes`): `q2_bits`-bit entries of the first row
/// (`n * d`), `log2(4p) = kappa + 2`-bit entries of the others (`n^2 * d`), rounded up to 64 bits.
#[must_use]
pub fn response_bytes(cfg: &SpiralConfig) -> u64 {
    let (n, kappa, q2) = (
        u64::from(cfg.n),
        u64::from(cfg.kappa),
        u64::from(cfg.q2_bits),
    );
    let bits = q2 * n * ring() + (kappa + 2) * n * n * ring();
    bits.div_ceil(64) * 8
}

/// Polynomials of the four key families: packing `n x ((n+1) x t_conv)`, expansion-left
/// `g x (2 x t_exp_left)`, expansion-right `(stop_round + 1) x (2 x t_exp_right)`, conversion `2 x 2 t_conv`.
fn key_polys(cfg: &SpiralConfig) -> (u64, u64) {
    let (n, t_conv) = (u64::from(cfg.n), u64::from(cfg.t_conv));
    let (tl, tr) = (u64::from(cfg.t_exp_left), u64::from(cfg.t_exp_right));
    let (g, sr) = (g(cfg) as u64, stop_round(cfg) as u64);
    // The upload leaves out the seed-derived first row of each matrix: `(rows - 1)` rows.
    let uploaded = n * n * t_conv + g * tl + (sr + 1) * tr + 2 * t_conv;
    let stored = n * (n + 1) * t_conv + g * 2 * tl + (sr + 1) * 2 * tr + 2 * 2 * t_conv;
    (uploaded, stored)
}

/// Bytes the client uploads once: the seed-compressed public parameters (`Params::setup_bytes`).
#[must_use]
pub fn setup_bytes(cfg: &SpiralConfig) -> u64 {
    SEED_BYTES + key_polys(cfg).0 * ring() * WORD
}

/// Bytes of the evaluation keys as the server stores them: the seed and every matrix in NTT form, both CRT
/// residues (`2 * d` words per polynomial).
#[must_use]
pub fn stored_key_bytes(cfg: &SpiralConfig) -> u64 {
    SEED_BYTES + key_polys(cfg).1 * ring() * CRT * WORD
}

/// Items the server holds for this shape: `dim0 * 2^nu2` (the free first dimension counts its real rows only).
#[must_use]
pub fn built_items(cfg: &SpiralConfig) -> u64 {
    cfg.num_items()
}

/// `u64` words of the preprocessed database: `n^2 * dim0 * 2^nu2 * d` (`server::db_words`).
#[must_use]
pub fn db_words(cfg: &SpiralConfig) -> u64 {
    built_items(cfg).saturating_mul(cfg.item_coefficients())
}

/// Bytes the client holds for its secret: `sk_gsw` (`n x 1`), `sk_reg` (`1 x 1`), their `[. | I]` extensions
/// (`n x (n+1)` and `1 x 2`) over `q`, and the decode copy of `sk_gsw` over `q2` in NTT form (`n x 1`), one
/// polynomial of `d` words each.
#[must_use]
pub fn client_secret_bytes(cfg: &SpiralConfig) -> u64 {
    let n = u64::from(cfg.n);
    (n + 1 + n * (n + 1) + 2 + n) * ring() * WORD
}

/// Cap on the length of an answer, whatever the configuration: `n = 4`, `q2_bits = 30`, `kappa = 16`: `d * (30 * 4 +
/// 18 * 16) / 8 = 208 896` bytes (`response_bytes` at its largest `validate`d configuration).
pub const MAX_ANSWER_BYTES: u64 = POLY_LEN as u64 * (MAX_Q2_BITS * 4 + 18 * 16) / 8;

/// A database shape resolved against a configuration (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The configuration as built: `dim0` real first-dimension rows and the fold dimension `nu2`.
    pub cfg: SpiralConfig,
    /// Items that hold cells: `ceil(cells / lambda)`.
    pub items: u64,
    /// `Lambda`: cells per item.
    pub lambda: u32,
    /// The cells of the database.
    pub cells: u64,
    /// Elements per cell.
    pub width: u32,
    /// The plaintext space.
    pub space: PlainSpace,
}

impl Layout {
    /// Resolve `cells` cells of `width` elements over `space` against the template `config` (its `dim0` is the
    /// largest first dimension and its `nu2` the fold dimension of a large database).
    ///
    /// The fold dimension shrinks for a small database, `nu2 = min(config.nu2, ceil(log2 items))`, and the
    /// first dimension is `dim0 = ceil(items / 2^nu2)` real rows (the free first dimension).
    ///
    /// # Errors
    ///
    /// [`Error::Mismatch`] for another plaintext space; [`Error::InvalidParams`] for an empty shape;
    /// [`Error::ShapeMismatch`] for a cell wider than one item; [`Error::TooLarge`] when the items exceed the
    /// template (`dim0 * 2^nu2`) or the allocation limit. Nothing is allocated.
    pub fn resolve(
        config: &SpiralConfig,
        limits: &Limits,
        space: PlainSpace,
        cells: u64,
        width: u32,
    ) -> Result<Layout> {
        if space.kappa() != config.kappa {
            return Err(Error::Mismatch {
                what: "plaintext space",
            });
        }
        if cells == 0 || width == 0 {
            return Err(Error::invalid("empty database shape"));
        }
        let capacity = config.item_coefficients();
        if u64::from(width) > capacity {
            return Err(Error::ShapeMismatch {
                what: "cell width (n^2 * ring-degree elements at most)",
                expected: capacity,
                got: u64::from(width),
            });
        }
        // `capacity <= 4^2 * 4096`, so `lambda` fits a `u32`.
        let lambda = u32::try_from(capacity / u64::from(width)).unwrap_or(u32::MAX);
        let items = cells.div_ceil(u64::from(lambda));
        let max_items = config.num_items();
        if items > max_items || items > u64::from(u32::MAX) {
            return Err(Error::TooLarge {
                what: "spiral items",
                words: items,
                max: max_items.min(u64::from(u32::MAX)),
            });
        }
        let nu2 = config.nu2.min(u64::BITS - (items - 1).leading_zeros());
        let dim0 = u32::try_from(items.div_ceil(1u64 << nu2)).unwrap_or(u32::MAX);
        let cfg = SpiralConfig {
            dim0,
            nu2,
            ..*config
        };
        cfg.validate()?;
        // `u64` words count as two `u32` words, as in `SpiralParams::with_limits`.
        limits.check("spiral database", db_words(&cfg).saturating_mul(2))?;
        Ok(Layout {
            cfg,
            items,
            lambda,
            cells,
            width,
            space,
        })
    }

    /// The arrangement `rows = items`, `lanes = Lambda`, `width = w`.
    #[must_use]
    pub fn arrangement(&self) -> MatrixShape {
        MatrixShape {
            rows: u32::try_from(self.items).unwrap_or(u32::MAX),
            lanes: self.lambda,
            width: self.width,
            space: self.space,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::SpiralParams;
    use crate::spiral::params::Q2_VALUES;

    fn cfg(n: u32, dim0: u32, nu2: u32) -> SpiralConfig {
        SpiralConfig {
            n,
            kappa: 7,
            dim0,
            nu2,
            t_gsw: 8,
            t_conv: 4,
            t_exp_left: 8,
            t_exp_right: 28,
            q2_bits: 19,
        }
    }

    #[test]
    fn the_modulus_is_the_vendored_one() {
        let p = SpiralParams::new(cfg(1, 4, 2)).unwrap();
        assert_eq!(p.vendored().modulus, Q);
        assert!(Q2_VALUES[19] > 0);
    }

    #[test]
    fn closed_forms_equal_the_vendored_parameter_functions() {
        for (n, dim0, nu2) in [
            (1, 1, 0),
            (1, 1, 3),
            (1, 2, 1),
            (1, 7, 2),
            (2, 25, 2),
            (2, 505, 6),
            (2, 1024, 6),
            (3, 100, 3),
            (4, 2048, 1),
        ] {
            let c = cfg(n, dim0, nu2);
            let p = SpiralParams::new(c).unwrap();
            let v = p.vendored();
            assert_eq!(g(&c), v.g(), "g {c:?}");
            assert_eq!(stop_round(&c), v.stop_round(), "stop_round {c:?}");
            assert_eq!(setup_bytes(&c), v.setup_bytes() as u64, "setup {c:?}");
            assert_eq!(query_bytes(), v.query_bytes() as u64);
            assert_eq!(response_bytes(&c), v.response_bytes() as u64, "{c:?}");
            assert_eq!(built_items(&c), v.num_items() as u64);
        }
    }

    #[test]
    fn the_answer_cap_is_the_largest_response() {
        let c = SpiralConfig {
            n: 4,
            kappa: 16,
            dim0: 1,
            nu2: 0,
            t_gsw: 1,
            t_conv: 1,
            t_exp_left: 1,
            t_exp_right: 1,
            q2_bits: 30,
        };
        assert_eq!(response_bytes(&c), MAX_ANSWER_BYTES);
        assert_eq!(MAX_ANSWER_BYTES, 208_896);
    }

    #[test]
    fn layout_follows_the_item_count() {
        let space = PlainSpace::pow2(7).unwrap();
        let limits = Limits::DEFAULT;
        let template = cfg(1, 128, 2);
        // 4096 elements per item, w = 3: Lambda = 1365.
        let one = Layout::resolve(&template, &limits, space, 1, 3).unwrap();
        assert_eq!(
            (one.lambda, one.items, one.cfg.dim0, one.cfg.nu2),
            (1365, 1, 1, 0)
        );
        let seven = Layout::resolve(&template, &limits, space, 8191, 3).unwrap();
        assert_eq!((seven.items, seven.cfg.dim0, seven.cfg.nu2), (7, 2, 2));
        let a = seven.arrangement();
        assert_eq!((a.rows, a.lanes, a.width), (7, 1365, 3));
        assert!(a.cells() >= 8191);
        // The largest database of the template, and one item more.
        let max_cells = template.num_items() * 1365;
        let full = Layout::resolve(&template, &limits, space, max_cells, 3).unwrap();
        assert_eq!((full.cfg.dim0, full.cfg.nu2), (128, 2));
        assert!(matches!(
            Layout::resolve(&template, &limits, space, max_cells + 1, 3),
            Err(Error::TooLarge { .. })
        ));
    }

    #[test]
    fn layout_rejects_bad_shapes_without_panicking() {
        let space = PlainSpace::pow2(7).unwrap();
        let template = cfg(1, 128, 2);
        let l = Limits::DEFAULT;
        assert!(matches!(
            Layout::resolve(&template, &l, PlainSpace::pow2(8).unwrap(), 4, 3),
            Err(Error::Mismatch { .. })
        ));
        for (cells, width) in [(0, 3), (4, 0)] {
            assert!(matches!(
                Layout::resolve(&template, &l, space, cells, width),
                Err(Error::InvalidParams { .. })
            ));
        }
        assert!(matches!(
            Layout::resolve(&template, &l, space, 4, 4097),
            Err(Error::ShapeMismatch { .. })
        ));
        for (cells, width) in [(u64::MAX, 3), (1 << 40, u32::MAX), (u64::MAX, 4096)] {
            assert!(Layout::resolve(&template, &l, space, cells, width).is_err());
        }
        let tiny_limit = Limits {
            max_buffer_words: 10,
        };
        assert!(matches!(
            Layout::resolve(&template, &tiny_limit, space, 4, 3),
            Err(Error::TooLarge { .. })
        ));
    }
}
