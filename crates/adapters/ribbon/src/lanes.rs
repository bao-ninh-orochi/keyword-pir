//! `RibbonLanes<W>`: the Ribbon as a [`LaneStructure`] (D25, D61), the structure that core's
//! [`Placer`](keyword_pir_core::lane::Placer) and compose's `LanePlacement` run on.
//!
//! - **`Item` is the band only** (start row and coefficient word): never a fingerprint or a payload.
//!   The `id` argument of `try_insert` is ignored (it is for structures that need it).
//! - **`Public`** is `{beta, band_seed}` ([`RibbonLanesPublic`], 36 bytes). It holds neither `rho`,
//!   nor the lane count, nor the codec, nor a fingerprint seed: those belong to the wrapper
//!   (D80 (2)). The HashLane lane hash is derived from the band seed inside this structure.
//! - **Hashing.** The band of a key is read from the XOF `ribbon/band` over the band seed: 32 bytes
//!   of coefficients (bit 0 forced to 1), a 64-bit word that is discarded (it keeps the stream
//!   layout independent of `beta`, and is the id LanePIR used for duplicate detection), then
//!   `start = below(rho - beta + 1)` (exactly uniform). The first `beta / 8` coefficient bytes are
//!   the little-endian word.
//! - **Solving** derives its free-row stream from the seed it is given (`ribbon/free-rows`, D60),
//!   so there is no RNG argument and the result does not depend on the thread count.
use std::marker::PhantomData;
use std::num::NonZeroU64;

use keyword_pir_core::lane::{Insertion, LaneRecords, LaneStructure};
use keyword_pir_core::wire::take;
use keyword_pir_core::{Error, QueryVector, Result, Seed, Wire};
use keyword_pir_hash::Xof;
use rand_chacha::ChaCha20Rng;

use crate::band::Band;
use crate::lane::Lane;
use crate::solve::solve_lane;
use crate::word::BandWord;

/// XOF domain of a key's band, and `derive` label of the band seed.
pub const BAND_LABEL: &str = "ribbon/band";
/// XOF domain of the HashLane public lane (keyed by the band seed).
pub const PUBLIC_LANE_LABEL: &str = "ribbon/public-lane";
/// `derive` label of the server-private free-row stream (derived inside [`RibbonLanes::solve`]).
pub const FREE_ROWS_LABEL: &str = "ribbon/free-rows";

/// What every lane shares: the band width and the band seed. Wire form: `beta` as `u32` LE, then
/// the 32 seed bytes (36 bytes, `payload_len == encoded_len`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibbonLanesPublic {
    /// The band width `beta` (`W::BITS`). [`RibbonLanes::solve`] and [`RibbonLanes::check_public`] compare it
    /// with `W::BITS`; `item`, `lane_hash` and `query_of` use `W::BITS` and ignore it, so a client calls
    /// `check_public` first (`LanePlacement` does in `locate` and `decode`, R1).
    pub beta: u32,
    /// The seed of the band hash.
    pub band_seed: [u8; 32],
}

impl Wire for RibbonLanesPublic {
    fn payload_len(&self) -> usize {
        36
    }
    fn encoded_len(&self) -> usize {
        36
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.beta.to_le_bytes());
        out.extend_from_slice(&self.band_seed);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let beta = u32::decode(input)?;
        let mut band_seed = [0u8; 32];
        band_seed.copy_from_slice(take(input, 32)?);
        Ok(RibbonLanesPublic { beta, band_seed })
    }
}

/// The Ribbon lane structure over band words of type `W` (`beta = W::BITS`).
pub struct RibbonLanes<W: BandWord>(PhantomData<fn() -> W>);

impl<W: BandWord> Clone for RibbonLanes<W> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<W: BandWord> Copy for RibbonLanes<W> {}
impl<W: BandWord> Default for RibbonLanes<W> {
    fn default() -> Self {
        Self::new()
    }
}
impl<W: BandWord> std::fmt::Debug for RibbonLanes<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RibbonLanes<beta={}>", W::BITS)
    }
}

impl<W: BandWord> RibbonLanes<W> {
    /// The structure; it has no configuration. The band hash supports the widths of
    /// [`supported_beta`](crate::word::supported_beta) (`32`, `64`, `128`, `256`); [`Ribbon::with_load`]
    /// refuses any other.
    ///
    /// [`Ribbon::with_load`]: crate::Ribbon::with_load
    #[must_use]
    pub fn new() -> Self {
        RibbonLanes(PhantomData)
    }

    /// The band of `key` at `rho` rows under `pp` (hash only, total). If `rho < beta` no band
    /// fits; the band is then placed at row 0 (valid for `rho = beta`), and every consumer
    /// rejects such a `rho` before using it.
    #[must_use]
    pub fn band(&self, pp: &RibbonLanesPublic, rho: u32, key: &[u8]) -> Band<W> {
        let mut xof = Xof::new(BAND_LABEL, &pp.band_seed, 0, key);
        let mut coeffs = [0u8; 32];
        xof.read(&mut coeffs);
        coeffs[0] |= 1;
        // The 64-bit id: read and dropped, so the stream layout does not depend on beta.
        let _id = xof.next_u64();
        let beta = W::BITS;
        // At least one start position, non-empty by type: `1 + (rho - beta)`.
        let span = NonZeroU64::MIN.saturating_add(u64::from(rho.saturating_sub(beta)));
        let start = u32::try_from(xof.below_nonzero(span)).unwrap_or(0);
        // `beta / 8` bytes, capped at the 32 read above: total for every `BandWord` (a width the
        // crate does not support, see `supported_beta`, gets a truncated word, never a panic).
        let nbytes = ((beta / 8) as usize).min(coeffs.len());
        let word = W::from_le_bytes(&coeffs[..nbytes]);
        // Bit 0 is forced above and `start < max(rho, beta) - beta + 1`, so both invariants of `Band::new` hold.
        Band::from_hash(start, word)
    }
}

impl<W: BandWord> LaneStructure for RibbonLanes<W> {
    type Public = RibbonLanesPublic;
    type Item = Band<W>;
    type Lane = Lane<W>;

    fn name(&self) -> String {
        format!("ribbon{{beta={}}}", W::BITS)
    }

    fn derive_public(&self, seed: &Seed) -> RibbonLanesPublic {
        RibbonLanesPublic {
            beta: W::BITS,
            band_seed: *seed.derive(BAND_LABEL).as_bytes(),
        }
    }

    fn min_rows(&self) -> u32 {
        W::BITS
    }

    fn item(&self, pp: &RibbonLanesPublic, rho: u32, key: &[u8]) -> Band<W> {
        self.band(pp, rho, key)
    }

    fn query_of(&self, item: &Band<W>) -> QueryVector {
        QueryVector::Sparse(item.rows().map(|r| (r, 1)).collect())
    }

    fn lane_hash(&self, pp: &RibbonLanesPublic, key: &[u8], lanes: u32) -> u32 {
        let mut xof = Xof::new(PUBLIC_LANE_LABEL, &pp.band_seed, 0, key);
        // `lanes == 0` has no lane to pick: by contract (and test) the answer is lane 0.
        NonZeroU64::new(u64::from(lanes))
            .map_or(0, |n| u32::try_from(xof.below_nonzero(n)).unwrap_or(0))
    }

    fn new_lane(&self, rho: u32) -> Result<Lane<W>> {
        Lane::new(rho).map_err(Error::from)
    }

    fn lane_words(&self, rho: u32) -> u64 {
        // A pivot is one `W`: `beta / 32` words.
        u64::from(rho) * u64::from((W::BITS / 32).max(1))
    }

    fn check_public(&self, pp: &RibbonLanesPublic) -> bool {
        pp.beta == W::BITS
    }

    fn try_insert(&self, lane: &mut Lane<W>, item: &Band<W>, _id: u32) -> Insertion {
        lane.try_insert(item)
    }

    fn is_full(&self, lane: &Lane<W>) -> bool {
        lane.is_full()
    }

    fn solve(
        &self,
        pp: &RibbonLanesPublic,
        rho: u32,
        items: &[Band<W>],
        recs: &dyn LaneRecords,
        seed: &Seed,
    ) -> Result<Vec<u16>> {
        if pp.beta != W::BITS {
            return Err(Error::Mismatch {
                what: "band width of the public parameters",
            });
        }
        let mut free: ChaCha20Rng = seed.derive(FREE_ROWS_LABEL).expand();
        let (solution, _stats) = solve_lane(rho, items, recs, &mut free)?;
        Ok(solution.into_data())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::word::U256;

    fn pp(seed: u64) -> RibbonLanesPublic {
        RibbonLanes::<u128>::new().derive_public(&Seed::from_u64(seed))
    }

    #[test]
    fn public_wire_is_36_bytes_and_round_trips() {
        let p = pp(1);
        let bytes = p.to_bytes();
        assert_eq!(
            (bytes.len(), p.payload_len(), p.encoded_len()),
            (36, 36, 36)
        );
        assert_eq!(RibbonLanesPublic::from_bytes(&bytes).unwrap(), p);
        assert!(RibbonLanesPublic::from_bytes(&bytes[..35]).is_err());
        let mut longer = bytes;
        longer.push(0);
        assert!(RibbonLanesPublic::from_bytes(&longer).is_err());
    }

    #[test]
    fn derive_public_uses_the_band_label_and_the_width() {
        let seed = Seed::from_u64(7);
        let p = RibbonLanes::<u64>::new().derive_public(&seed);
        assert_eq!(p.beta, 64);
        assert_eq!(&p.band_seed, seed.derive("ribbon/band").as_bytes());
        assert_eq!(RibbonLanes::<U256>::new().min_rows(), 256);
        assert_eq!(RibbonLanes::<u128>::new().name(), "ribbon{beta=128}");
    }

    #[test]
    fn band_is_deterministic_valid_and_independent_of_nothing_but_its_inputs() {
        let s = RibbonLanes::<u128>::new();
        let p = pp(2);
        for i in 0u64..200 {
            let key = i.to_le_bytes();
            let a = s.item(&p, 10_000, &key);
            assert_eq!(a, s.item(&p, 10_000, &key));
            assert!(a.coeffs().bit(0));
            assert!(a.start() + 128 <= 10_000);
        }
        // Another seed or another key moves the band.
        let key = 5u64.to_le_bytes();
        assert_ne!(s.item(&p, 10_000, &key), s.item(&pp(3), 10_000, &key));
        assert_ne!(
            s.item(&p, 10_000, &key),
            s.item(&p, 10_000, &6u64.to_le_bytes())
        );
    }

    #[test]
    fn band_is_total_below_beta() {
        let s = RibbonLanes::<u128>::new();
        let b = s.item(&pp(1), 5, b"k");
        assert_eq!(b.start(), 0);
        assert!(b.coeffs().bit(0));
        let b = s.item(&pp(1), 0, b"k");
        assert_eq!(b.start(), 0);
    }

    /// The pinned stream: `ribbon/band` over the all-bytes seed 00..1f (kats.json,
    /// `ribbon_band_info`): coefficients, the discarded id, and the start at rho = 10 000.
    #[test]
    fn band_matches_the_hash_crate_known_answers() {
        let mut seed = [0u8; 32];
        for (i, b) in seed.iter_mut().enumerate() {
            *b = u8::try_from(i).unwrap();
        }
        let p = RibbonLanesPublic {
            beta: 128,
            band_seed: seed,
        };
        let s = RibbonLanes::<u128>::new();
        let cases: [(&[u8], &str, u32); 3] = [
            (
                b"",
                "eb04a1ed92b5c52b062b499c27a4a8b22818ea806f5fb8fd417ac2407eaabd34",
                8763,
            ),
            (
                b"key",
                "a5083cc72e466d22d40920807eefc3e28d082032f072300ae41da466105e442d",
                434,
            ),
            (
                &42u64.to_le_bytes(),
                "23bf94f465d0ac6f7a45cadccf5259825bcb97d452c7a7124ccb287ab48e7fdc",
                1140,
            ),
        ];
        for (key, coeffs_hex, start) in cases {
            let b = s.item(&p, 10_000, key);
            let bytes: Vec<u8> = (0..16)
                .map(|i| u8::from_str_radix(&coeffs_hex[2 * i..2 * i + 2], 16).unwrap())
                .collect();
            assert_eq!(b.coeffs(), u128::from_le_bytes(bytes.try_into().unwrap()));
            assert_eq!(b.start(), start);
        }
    }

    #[test]
    fn query_of_lists_the_band_rows_ascending_with_coefficient_one() {
        let s = RibbonLanes::<u32>::new();
        let band = Band::<u32>::new(10, 0b1011, 64).unwrap();
        assert_eq!(
            s.query_of(&band),
            QueryVector::Sparse(vec![(10, 1), (11, 1), (13, 1)])
        );
        let p = RibbonLanes::<u128>::new().derive_public(&Seed::from_u64(4));
        let b = RibbonLanes::<u128>::new().item(&p, 4_096, b"x");
        let q = RibbonLanes::<u128>::new().query_of(&b);
        q.validate(4_096, keyword_pir_core::PlainSpace::pow2(9).unwrap())
            .unwrap();
    }

    #[test]
    fn lane_hash_is_in_range_and_roughly_uniform() {
        let s = RibbonLanes::<u128>::new();
        let p = pp(5);
        let lanes = 8u32;
        let mut counts = [0u32; 8];
        for i in 0u64..4_000 {
            let l = s.lane_hash(&p, &i.to_le_bytes(), lanes);
            assert!(l < lanes);
            counts[l as usize] += 1;
        }
        assert!(counts.iter().all(|&c| c > 350 && c < 650), "{counts:?}");
        assert_eq!(s.lane_hash(&p, b"k", 1), 0);
        assert_eq!(s.lane_hash(&p, b"k", 0), 0);
    }

    #[test]
    fn rejected_insert_leaves_the_lane_bitwise_equal() {
        let s = RibbonLanes::<u64>::new();
        let p = RibbonLanes::<u64>::new().derive_public(&Seed::from_u64(6));
        let rho = 64u32;
        let mut lane = s.new_lane(rho).unwrap();
        let mut rejected = 0u32;
        for i in 0u32..10_000 {
            let band = s.item(&p, rho, &i.to_le_bytes());
            let before = lane.clone();
            match s.try_insert(&mut lane, &band, i) {
                Insertion::Accepted { .. } => assert_ne!(lane, before),
                Insertion::Rejected { .. } => {
                    rejected += 1;
                    assert_eq!(lane, before);
                }
            }
        }
        assert!(rejected > 0 && s.is_full(&lane));
    }

    #[test]
    fn check_public_accepts_only_this_width() {
        let s = RibbonLanes::<u128>::new();
        let mut p = pp(8);
        assert!(s.check_public(&p));
        for beta in [0, 32, 64, 256, u32::MAX] {
            p.beta = beta;
            assert!(!s.check_public(&p), "beta {beta}");
        }
        assert!(
            RibbonLanes::<u64>::new()
                .check_public(&RibbonLanes::<u64>::new().derive_public(&Seed::from_u64(8)))
        );
    }

    #[test]
    fn lane_words_counts_a_pivot_as_beta_over_32_words() {
        assert_eq!(RibbonLanes::<u32>::new().lane_words(10), 10);
        assert_eq!(RibbonLanes::<u64>::new().lane_words(10), 20);
        assert_eq!(RibbonLanes::<u128>::new().lane_words(10), 40);
        assert_eq!(RibbonLanes::<U256>::new().lane_words(10), 80);
        assert_eq!(
            RibbonLanes::<u128>::new().lane_words(u32::MAX),
            4 * u64::from(u32::MAX)
        );
    }

    /// The repro of issue 37: 4096 lanes of `u32::MAX` rows would be 64 GiB each; the placer refuses with a typed
    /// error before it allocates anything.
    #[test]
    fn the_placer_checks_memory_before_it_opens_lanes() {
        use keyword_pir_core::lane::{PlacementPolicy, Placer};
        use keyword_pir_core::{ErrorKind, Limits};
        let s = RibbonLanes::<u128>::new();
        let policy = PlacementPolicy::AnyLane { eta: 4, l0: 4096 };
        let e = Placer::new(&s, policy, u32::MAX, u32::MAX).err().unwrap();
        assert_eq!(e.kind(), ErrorKind::TooLarge, "{e:?}");
        // One lane that is just over the ceiling, then just under it.
        let lim = Limits {
            max_buffer_words: 4 * 1000,
        };
        let one = PlacementPolicy::FirstFit { cap: Some(1) };
        assert!(Placer::with_limits(&s, one, 1001, 8, &lim).is_err());
        assert!(Placer::with_limits(&s, one, 1000, 8, &lim).is_ok());
    }

    #[test]
    fn new_lane_rejects_rho_below_beta() {
        let s = RibbonLanes::<u128>::new();
        assert!(s.new_lane(127).is_err());
        assert!(s.new_lane(0).is_err());
        assert!(s.new_lane(128).is_ok());
    }
}
