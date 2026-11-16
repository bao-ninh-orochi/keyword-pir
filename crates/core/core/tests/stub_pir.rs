//! Proves the PIR traits are implementable from outside the crate with a trivial plaintext "PIR" that is
//! simultaneously an `IndexPir`, `AdditivePir` and `LinearAnswerPir`; checks `'static + Send` of every associated
//! type; and checks that the two capability checks do not clash (E0034).
#![allow(clippy::unit_arg)] // the plaintext PIR has a unit ClientPriv
use keyword_pir_core::rand_core::{CryptoRng, SeedableRng};
use keyword_pir_core::*;
use rand_chacha::ChaCha20Rng;
use std::any::Any;

/// Plaintext PIR over `lanes` lanes: the query is the dense unit vector of the row, the answer is the whole row.
struct PlainPir {
    lanes: u32,
    space: PlainSpace,
}

#[derive(Clone, Debug, PartialEq)]
struct PlainPublic {
    rows: u32,
    lanes: u32,
    width: u32,
    kappa: u32,
}
wire_struct!(PlainPublic {
    rows,
    lanes,
    width,
    kappa
});

struct PlainDb(CellMatrix);

impl PlainPir {
    fn shape_of(&self, cells: u64, width: u32) -> Result<MatrixShape> {
        let rows = u32::try_from(cells.div_ceil(u64::from(self.lanes)))
            .map_err(|_| Error::invalid("too many rows"))?;
        Ok(MatrixShape {
            rows,
            lanes: self.lanes,
            width,
            space: self.space,
        })
    }

    fn plan_of(&self, s: MatrixShape) -> Plan {
        let bf = BoundForm {
            label: "plaintext",
            delta: Log2Prob::ZERO,
            delta_lin: Log2Prob::ZERO,
        };
        Plan {
            sizes: Sizes {
                query: 2 * u64::from(s.rows),
                answer: 2 * s.omega(),
                partial: 2 * s.omega(),
                public: 16,
                server_resident: 2 * s.cells() * u64::from(s.width),
                ..Default::default()
            },
            work: Work {
                macs: u64::from(s.rows) * s.omega(),
                cells_processed: s.cells(),
            },
            bounds: PirBounds {
                paper: bf,
                alt: None,
            },
            arrangement: s,
        }
    }

    fn product(db: &CellMatrix, x: &[u16]) -> Vec<u16> {
        let mask = u32::from(db.space().mask());
        let om = usize::try_from(db.omega()).unwrap();
        let mut acc = vec![0u32; om];
        for (r, &c) in x.iter().enumerate() {
            let row = db.row(u32::try_from(r).unwrap()).unwrap();
            for (a, &v) in acc.iter_mut().zip(row) {
                *a = a.wrapping_add(u32::from(c) * u32::from(v));
            }
        }
        acc.into_iter()
            .map(|a| u16::try_from(a & mask).unwrap())
            .collect()
    }
}

impl IndexPir for PlainPir {
    type Public = PlainPublic;
    type ClientPriv = ();
    type ServerDb = PlainDb;
    type Query = Vec<u16>;
    type QueryState = u32; // the lane
    type Answer = Vec<u16>;

    fn info(&self) -> PirInfo {
        PirInfo {
            id: "plain",
            citation: "none",
            caps: Caps::ADDITIVE | Caps::LINEAR_ANSWER | Caps::SAME_SLOT_MERGE,
            servers: 1,
            profile: Profile::Reference,
            security: None,
        }
    }
    fn plain_space(&self) -> PlainSpace {
        self.space
    }
    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        Ok(self.plan_of(self.shape_of(shape.cells, shape.width)?))
    }
    fn plan_for(&self, pp: &PlainPublic) -> Result<Plan> {
        let space = PlainSpace::pow2(pp.kappa)?;
        Ok(self.plan_of(MatrixShape {
            rows: pp.rows,
            lanes: pp.lanes,
            width: pp.width,
            space,
        }))
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let m = db.into_matrix(self.lanes)?;
        self.setup_matrix(m, ctx, rng)
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &PlainPublic,
        _cpriv: &mut (),
        index: u64,
        rng: &mut R,
    ) -> Result<(Vec<u16>, u32)> {
        let shape = self.plan_for(pp)?.arrangement;
        let (row, lane) = shape.locate(index)?;
        self.query_vector(pp, &mut (), &QueryVector::Unit(row), rng)
            .map(|(q, _)| (q, lane))
    }
    fn answer(&self, pp: &PlainPublic, db: &PlainDb, q: &Vec<u16>) -> Result<Vec<u16>> {
        if q.len() != pp.rows as usize {
            return Err(Error::ShapeMismatch {
                what: "query",
                expected: u64::from(pp.rows),
                got: q.len() as u64,
            });
        }
        Ok(Self::product(&db.0, q))
    }
    fn recover(&self, pp: &PlainPublic, c: &mut (), lane: u32, a: &Vec<u16>) -> Result<Vec<u16>> {
        self.recover_sum(&[pp], &mut [c], vec![lane], a, lane)
    }
}

impl AdditivePir for PlainPir {
    type Partial = Vec<u16>;

    fn answer_partial(&self, pp: &PlainPublic, db: &PlainDb, q: &Vec<u16>) -> Result<Vec<u16>> {
        self.answer(pp, db, q)
    }
    fn finalize(&self, _pp: &PlainPublic, partial: Vec<u16>) -> Result<Vec<u16>> {
        Ok(partial)
    }
    fn aggregate(&self, pps: &[&PlainPublic], partials: Vec<Vec<u16>>) -> Result<Vec<u16>> {
        if pps.len() != partials.len() {
            return Err(Error::Mismatch {
                what: "pps and partials differ in length",
            });
        }
        let mask = self.space.mask();
        let mut it = partials.into_iter();
        let mut acc = it.next().ok_or_else(|| Error::invalid("no partials"))?;
        for p in it {
            if p.len() != acc.len() {
                return Err(Error::ShapeMismatch {
                    what: "partial",
                    expected: acc.len() as u64,
                    got: p.len() as u64,
                });
            }
            acc.iter_mut()
                .zip(p)
                .for_each(|(a, b)| *a = a.wrapping_add(b) & mask);
        }
        Ok(acc)
    }
    fn recover_sum(
        &self,
        pps: &[&PlainPublic],
        cprivs: &mut [&mut ()],
        states: Vec<u32>,
        answer: &Vec<u16>,
        slot: u32,
    ) -> Result<Vec<u16>> {
        let first = pps.first().ok_or_else(|| Error::invalid("no instances"))?;
        if pps.len() != cprivs.len() || pps.len() != states.len() {
            return Err(Error::Mismatch {
                what: "pps, cprivs and states differ in length",
            });
        }
        if slot >= first.lanes {
            return Err(Error::IndexOutOfRange {
                what: "merge slot",
                index: u64::from(slot),
                bound: u64::from(first.lanes),
            });
        }
        let w = first.width as usize;
        if states.iter().any(|&s| s != slot) {
            return Err(Error::Misaligned { slots: states });
        }
        let lo = slot as usize * w;
        answer
            .get(lo..lo + w)
            .map(<[u16]>::to_vec)
            .ok_or(Error::Mismatch {
                what: "answer length",
            })
    }
    fn alignment(&self, pp: &PlainPublic) -> Result<Alignment> {
        Ok(if pp.lanes > 1 {
            Alignment::SameSlot
        } else {
            Alignment::Any
        })
    }
    fn log2_correctness_sum(&self, _pps: &[&PlainPublic]) -> Result<Log2Prob> {
        Ok(Log2Prob::ZERO)
    }
}

impl LinearAnswerPir for PlainPir {
    fn plan_matrix(&self, shape: &MatrixShape) -> Result<Plan> {
        Ok(self.plan_of(*shape))
    }
    fn setup_matrix<R: CryptoRng + ?Sized>(
        &self,
        db: CellMatrix,
        _ctx: &mut BuildCtx,
        _rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        if db.space() != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space",
            });
        }
        let public = PlainPublic {
            rows: db.rows(),
            lanes: db.lanes(),
            width: db.width(),
            kappa: self.space.kappa(),
        };
        Ok(PirSetup {
            public,
            client: (),
            server: PlainDb(db),
        })
    }
    fn query_vector<R: CryptoRng + ?Sized>(
        &self,
        pp: &PlainPublic,
        _cpriv: &mut (),
        x: &QueryVector,
        _rng: &mut R,
    ) -> Result<(Vec<u16>, u32)> {
        x.validate(pp.rows, self.space)?;
        let mut dense = vec![0u16; pp.rows as usize];
        match x {
            QueryVector::Unit(r) => dense[*r as usize] = 1,
            QueryVector::Sparse(s) => s.iter().for_each(|&(r, c)| dense[r as usize] = c),
            QueryVector::Dense(d) => dense.copy_from_slice(d),
            _ => return Err(Error::unsupported("query vector kind")),
        }
        Ok((dense, 0))
    }
    fn recover_vector(
        &self,
        _pp: &PlainPublic,
        _c: &mut (),
        _st: u32,
        a: &Vec<u16>,
    ) -> Result<Vec<u16>> {
        Ok(a.clone())
    }
    fn matrix_shape(&self, pp: &PlainPublic) -> Result<MatrixShape> {
        Ok(self.plan_for(pp)?.arrangement)
    }
}

fn pir(lanes: u32) -> PlainPir {
    PlainPir {
        lanes,
        space: PlainSpace::pow2(5).unwrap(),
    }
}

fn db(n: u64, w: u32, salt: u16) -> CellArray {
    let data = (0..n * u64::from(w))
        .map(|i| u16::try_from((i * 7 + u64::from(salt)) % 32).unwrap())
        .collect();
    CellArray::new(PlainSpace::pow2(5).unwrap(), w, data).unwrap()
}

#[test]
fn round_trip_through_generic_and_dyn_rngs() {
    let p = pir(4);
    let src = db(10, 3, 1);
    let mut ctx = BuildCtx::new(Seed::from_u64(7));
    let mut rng = ChaCha20Rng::seed_from_u64(1);
    let dyn_rng: &mut dyn CryptoRng = &mut rng; // R = dyn CryptoRng (?Sized)
    let PirSetup {
        public,
        mut client,
        server,
    } = p.setup(src.clone(), &mut ctx, dyn_rng).unwrap();
    assert_eq!(
        p.plan(&DbShape {
            cells: 10,
            width: 3,
            space: p.plain_space()
        })
        .unwrap(),
        p.plan_for(&public).unwrap()
    ); // I4
    let q_payload = p.plan_for(&public).unwrap().sizes.query;
    let mut rng = ChaCha20Rng::seed_from_u64(2);
    for i in 0..10u64 {
        let (q, st) = p.query(&public, &mut client, i, &mut rng).unwrap();
        assert_eq!(q.payload_len() as u64, q_payload);
        assert_eq!(Vec::<u16>::from_bytes(&q.to_bytes()).unwrap(), q);
        let a = p.answer(&public, &server, &q).unwrap();
        assert_eq!(
            p.recover(&public, &mut client, st, &a).unwrap(),
            src.cell(i).unwrap()
        );
    }
    assert!(p.query(&public, &mut client, 12, &mut rng).is_err()); // padded tail cells 10, 11 exist; 12 does not
    assert!(p.client_init(&public).is_err());
}

#[test]
fn both_capability_checks_resolve_without_e0034() {
    let p = pir(2);
    // Both traits are in scope through `keyword_pir_core::*`; the distinct names keep these calls unambiguous.
    assert!(p.additive_available().is_ok());
    assert!(p.linear_available().is_ok());
    assert!(p.info().caps.contains(Caps::ADDITIVE | Caps::LINEAR_ANSWER));
    assert_eq!(p.alignment_hint(), AlignmentHint::MayPack);
    assert!(!p.requires_equal_parts());
}

#[test]
fn sigma_hom_shape_sum_of_three_instances_in_one_slot() {
    let p = pir(4);
    let mut rng = ChaCha20Rng::seed_from_u64(3);
    let mut ctx = BuildCtx::new(Seed::from_u64(9));
    let sizes = [10u64, 7, 13]; // unequal row counts are allowed
    // Parallel vectors, not a Vec<PirSetup<P>>: one setup cannot lend `&pp` and `&mut cpriv` of a Vec element
    // while the other instances' `&pp` are also borrowed.
    let (mut publics, mut clients, mut servers, mut srcs) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (j, n) in sizes.iter().enumerate() {
        let mut child = ctx.child_indexed("part", u32::try_from(j).unwrap());
        let src = db(*n, 2, j as u16);
        let s = p.setup(src.clone(), &mut child, &mut rng).unwrap();
        ctx.absorb(child, Some(u32::try_from(j).unwrap()));
        publics.push(s.public);
        clients.push(s.client);
        servers.push(s.server);
        srcs.push(src);
    }
    let pps: Vec<&PlainPublic> = publics.iter().collect();
    let idx = [5u64, 1, 9]; // all i mod 4 == 1
    assert_eq!(p.alignment(pps[0]).unwrap(), Alignment::SameSlot);
    let slots: Vec<u32> = pps
        .iter()
        .zip(idx)
        .map(|(pp, i)| p.merge_slot(pp, i).unwrap())
        .collect();
    assert_eq!(slots, [1, 1, 1]);
    let (mut partials, mut states) = (Vec::new(), Vec::new());
    for j in 0..3 {
        let (q, st) = p.query(pps[j], &mut clients[j], idx[j], &mut rng).unwrap();
        partials.push(p.answer_partial(pps[j], &servers[j], &q).unwrap());
        states.push(st);
    }
    let ans = p.aggregate(&pps, partials).unwrap();
    // recover_sum needs `&mut [&mut ClientPriv]`: one Vec<&mut _> per call, outside the timed path
    let mut cprivs: Vec<&mut ()> = clients.iter_mut().collect();
    let got = p.recover_sum(&pps, &mut cprivs, states, &ans, 1).unwrap();
    let want: Vec<u16> = (0..2)
        .map(|e| {
            srcs.iter()
                .zip(idx)
                .map(|(src, i)| src.cell(i).unwrap()[e])
                .sum::<u16>()
                % 32
        })
        .collect();
    assert_eq!(got, want);
    assert_eq!(ctx.take_phases().len(), 0);
}

/// The length contract of `aggregate` and `recover_sum` (trait docs): equal lengths, `slot < lanes`.
#[test]
fn additive_length_contract_is_checked() {
    let p = pir(4);
    let mut rng = ChaCha20Rng::seed_from_u64(3);
    let mut ctx = BuildCtx::new(Seed::from_u64(9));
    let mut s = p.setup(db(8, 2, 0), &mut ctx, &mut rng).unwrap();
    let (q, st) = p.query(&s.public, &mut s.client, 5, &mut rng).unwrap();
    let part = p.answer_partial(&s.public, &s.server, &q).unwrap();
    let pp = &s.public;
    let kind = |r: Result<Vec<u16>>| r.unwrap_err().kind();
    // control: d = 1 everywhere
    let ans = p.aggregate(&[pp], vec![part.clone()]).unwrap();
    let ok = p
        .recover_sum(&[pp], &mut [&mut s.client], vec![st], &ans, 1)
        .unwrap();
    assert_eq!(ok.len(), 2);
    assert_eq!(
        kind(p.aggregate(&[pp, pp], vec![part.clone()])),
        ErrorKind::Mismatch
    );
    assert_eq!(kind(p.aggregate(&[pp], vec![])), ErrorKind::Mismatch);
    assert_eq!(
        kind(p.recover_sum(&[pp, pp], &mut [&mut s.client], vec![1], &ans, 1)),
        ErrorKind::Mismatch
    );
    assert_eq!(
        kind(p.recover_sum(&[pp], &mut [&mut s.client], vec![1, 1], &ans, 1)),
        ErrorKind::Mismatch
    );
    assert_eq!(
        kind(p.recover_sum(&[pp], &mut [&mut s.client], vec![4], &ans, 4)),
        ErrorKind::IndexOutOfRange
    );
}

#[test]
fn linear_answer_returns_all_omega_columns() {
    let p = pir(3);
    let src = db(9, 2, 4);
    let mut rng = ChaCha20Rng::seed_from_u64(5);
    let mut ctx = BuildCtx::new(Seed::from_u64(1));
    let m = src.clone().into_matrix(3).unwrap();
    let PirSetup {
        public,
        mut client,
        server,
    } = p.setup_matrix(m, &mut ctx, &mut rng).unwrap();
    assert_eq!(
        p.matrix_shape(&public).unwrap(),
        p.plan_for(&public).unwrap().arrangement
    ); // N5
    let (q, st) = p
        .query_vector(
            &public,
            &mut client,
            &QueryVector::Sparse(vec![(0, 1), (2, 3)]),
            &mut rng,
        )
        .unwrap();
    let y = p
        .recover_vector(
            &public,
            &mut client,
            st,
            &p.answer(&public, &server, &q).unwrap(),
        )
        .unwrap();
    assert_eq!(y.len() as u64, p.matrix_shape(&public).unwrap().omega());
    let bad = p.query_vector(
        &public,
        &mut client,
        &QueryVector::Dense(vec![0; 2]),
        &mut rng,
    );
    assert_eq!(bad.unwrap_err().kind(), ErrorKind::ShapeMismatch); // N4
}

// ---- 'static + Send of every associated type, and Box<dyn Any> (E0310 control) ----

#[allow(clippy::type_complexity)] // the return type mirrors the two boxed-state lists the test compares
fn box_everything<P: AdditivePir>(
    public: P::Public,
    client: P::ClientPriv,
    server: P::ServerDb,
    query: P::Query,
    state: P::QueryState,
    answer: P::Answer,
    partial: P::Partial,
) -> (Vec<Box<dyn Any + Send + Sync>>, Vec<Box<dyn Any + Send>>) {
    (
        vec![
            Box::new(public),
            Box::new(server),
            Box::new(query),
            Box::new(answer),
        ],
        vec![Box::new(client), Box::new(state), Box::new(partial)],
    )
}

#[test]
fn associated_types_box_into_dyn_any() {
    let boxed = box_everything::<PlainPir>(
        PlainPublic {
            rows: 1,
            lanes: 1,
            width: 1,
            kappa: 5,
        },
        (),
        PlainDb(CellMatrix::new(PlainSpace::pow2(5).unwrap(), 1, 1, 1, vec![0]).unwrap()),
        vec![1],
        0,
        vec![0],
        vec![0],
    );
    assert_eq!((boxed.0.len(), boxed.1.len()), (4, 3));
    fn send<T: Send>() {}
    fn sync<T: Sync>() {}
    send::<PirSetup<PlainPir>>();
    sync::<<PlainPir as IndexPir>::Public>();
}
