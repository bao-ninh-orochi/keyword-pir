//! # keyword-pir-template-pir
//!
//! **TEMPLATE, INSECURE, NOT FOR USE.** [`TemplatePir`] is a plaintext index PIR: the query holds the index in the
//! clear and the answer is the requested cell. It exists so that a contributor can copy a small, compiling
//! implementation of [`IndexPir`] together with its `Wire` types and its conformance test
//! (`tests/conformance.rs`), then replace the body of each method.
//!
//! # What to replace
//!
//! - `info`: the catalogue id, the citation key, the capability flags and the security claim. A real scheme
//!   states its claim (`security: Some(SecurityClaim { .. })`); this one must not.
//! - `setup`: build `pp`, `cpriv` and `DB~`. Public and server-side material may depend only on
//!   `(self, db, ctx.seed())` (rule S1); client secrets come only from `rng` (rule S2).
//! - `query`, `answer`, `recover`: the protocol. `recover` consumes the [`TemplateState`].
//! - `plan` and `plan_for`: the analytic sizes, work and bounds. Law I4 requires
//!   `plan(shape_of(db)) == plan_for(pp)`, and every payload size must equal what the `Wire` types report.
//! - Optional capability traits (`AdditivePir`, `LinearAnswerPir`) are added as separate `impl` blocks, with
//!   `additive_conformance!` or `linear_answer_conformance!` next to the `index_pir_conformance!` line.
//!
//! # Hashing
//!
//! A real plugin derives every seed through a label constant and `Seed::derive`; this template derives one
//! public salt, `ctx.seed().derive("template-pir/salt")`, only so that the public parameters depend on the seed
//! (law I3 checks that another seed gives another `Public`).
#![warn(missing_debug_implementations)]
use keyword_pir_core::num::u64_of;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    BoundForm, Caps, CellArray, DbShape, Error, IndexPir, Limits, Log2Prob, MatrixShape, PirBounds,
    PirInfo, PirSetup, PlainSpace, Plan, Profile, Result, Sizes, Work, wire_struct,
};

/// The template PIR over `Z_{2^kappa}`. Insecure: see the crate documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplatePir {
    space: PlainSpace,
}

impl TemplatePir {
    /// A template PIR over `Z_{2^kappa}`; `kappa` must be in `1..=16`, otherwise [`Error::InvalidParams`].
    pub fn new(kappa: u32) -> Result<Self> {
        if !(1..=16).contains(&kappa) {
            return Err(Error::invalid("template pir kappa must be in 1..=16"));
        }
        Ok(TemplatePir {
            space: PlainSpace::pow2(kappa)?,
        })
    }

    /// Check a shape and return `(cells, width)` as the `u32` row count and width the plan needs.
    fn checked(&self, space: PlainSpace, cells: u64, width: u32) -> Result<(u32, u32)> {
        if space != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space",
            });
        }
        if cells == 0 || width == 0 {
            return Err(Error::invalid("empty database shape"));
        }
        // Sizes that came from a server-supplied `Public` are bounded before anything allocates (ONR-005).
        // `Limits` counts `u32` words and the cells are `u16` elements: `check_u16` converts, two per word.
        Limits::DEFAULT.check_u16("template pir cells", cells.saturating_mul(u64::from(width)))?;
        let rows = u32::try_from(cells).map_err(|_| Error::TooLarge {
            what: "template pir rows",
            words: cells,
            max: u64::from(u32::MAX),
        })?;
        Ok((rows, width))
    }

    fn plan_of(&self, rows: u32, width: u32) -> Plan {
        let w = u64::from(width);
        let n = u64::from(rows);
        Plan {
            sizes: Sizes {
                query: 16,
                // The answer is one cell: a `Vec<u16>` of `w` elements, 2 bytes each, without framing.
                answer: 2 * w,
                partial: 0,
                hint: 0,
                public: PUBLIC_BYTES,
                client_resident: 0,
                server_resident: 2 * n * w,
            },
            work: Work {
                macs: 0,
                cells_processed: 1,
            },
            bounds: PirBounds {
                paper: BoundForm {
                    label: "exact",
                    delta: Log2Prob::ZERO,
                    delta_lin: Log2Prob::ZERO,
                },
                alt: None,
            },
            arrangement: MatrixShape {
                rows,
                lanes: 1,
                width,
                space: self.space,
            },
        }
    }
}

/// Label of the public salt seed (`ctx.seed().derive(SALT)`).
const SALT: &str = "template-pir/salt";

/// Payload bytes of [`TemplatePublic`]: cells 8, width 4, kappa 4, salt 8.
const PUBLIC_BYTES: u64 = 24;

/// `pp`: the shape of the database and a seed-dependent salt. Self-describing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplatePublic {
    cells: u64,
    width: u32,
    kappa: u32,
    salt: u64,
}
wire_struct!(TemplatePublic {
    cells,
    width,
    kappa,
    salt
});

/// `DB~`: the cells themselves.
#[derive(Clone, Debug)]
pub struct TemplateDb(CellArray);

/// `qu`: eight bytes of client randomness and the index in the clear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateQuery {
    nonce: [u8; 8],
    index: u64,
}
wire_struct!(TemplateQuery { nonce, index });

/// `st`: what the client keeps between `query` and `recover`. Single use.
#[derive(Debug)]
pub struct TemplateState {
    index: u64,
}

/// `ans`: one cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateAnswer {
    cell: Vec<u16>,
}
wire_struct!(TemplateAnswer { cell });

impl IndexPir for TemplatePir {
    type Public = TemplatePublic;
    type ClientPriv = ();
    type ServerDb = TemplateDb;
    type Query = TemplateQuery;
    type QueryState = TemplateState;
    type Answer = TemplateAnswer;

    fn info(&self) -> PirInfo {
        PirInfo {
            id: "template-pir",
            citation: "none",
            caps: Caps::NONE,
            servers: 1,
            profile: Profile::Reference,
            security: None,
        }
    }

    fn plain_space(&self) -> PlainSpace {
        self.space
    }

    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        let (rows, width) = self.checked(shape.space, shape.cells, shape.width)?;
        Ok(self.plan_of(rows, width))
    }

    fn plan_for(&self, pp: &TemplatePublic) -> Result<Plan> {
        if pp.kappa != self.space.kappa() {
            return Err(Error::Mismatch {
                what: "plaintext space of the template pp",
            });
        }
        let (rows, width) = self.checked(self.space, pp.cells, pp.width)?;
        Ok(self.plan_of(rows, width))
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut keyword_pir_core::BuildCtx,
        _rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        self.checked(db.space(), db.len(), db.width())?;
        let salt_seed = ctx.seed().derive(SALT);
        let salt = u64::from_le_bytes(salt_seed.as_bytes()[..8].try_into().unwrap_or([0; 8]));
        let public = TemplatePublic {
            cells: db.len(),
            width: db.width(),
            kappa: self.space.kappa(),
            salt,
        };
        Ok(PirSetup {
            public,
            client: (),
            server: TemplateDb(db),
        })
    }

    fn client_init(&self, _pp: &TemplatePublic) -> Result<()> {
        Ok(())
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &TemplatePublic,
        _cpriv: &mut (),
        index: u64,
        rng: &mut R,
    ) -> Result<(TemplateQuery, TemplateState)> {
        if index >= pp.cells {
            return Err(Error::IndexOutOfRange {
                what: "cell",
                index,
                bound: pp.cells,
            });
        }
        let nonce = rng.next_u64().to_le_bytes();
        Ok((TemplateQuery { nonce, index }, TemplateState { index }))
    }

    fn answer(
        &self,
        _pp: &TemplatePublic,
        db: &TemplateDb,
        query: &TemplateQuery,
    ) -> Result<TemplateAnswer> {
        // The query is untrusted input: a bad index is an error, never a panic (ONR-005).
        let cell = db.0.cell(query.index).ok_or(Error::IndexOutOfRange {
            what: "cell",
            index: query.index,
            bound: db.0.len(),
        })?;
        Ok(TemplateAnswer {
            cell: cell.to_vec(),
        })
    }

    fn recover(
        &self,
        pp: &TemplatePublic,
        _cpriv: &mut (),
        state: TemplateState,
        answer: &TemplateAnswer,
    ) -> Result<Vec<u16>> {
        let width = u64::from(pp.width);
        let got = u64_of(answer.cell.len());
        if got != width {
            return Err(Error::ShapeMismatch {
                what: "template answer",
                expected: width,
                got,
            });
        }
        if state.index >= pp.cells {
            return Err(Error::IndexOutOfRange {
                what: "template query state cell",
                index: state.index,
                bound: pp.cells,
            });
        }
        let mask = self.space.mask();
        Ok(answer.cell.iter().map(|v| v & mask).collect())
    }
}
