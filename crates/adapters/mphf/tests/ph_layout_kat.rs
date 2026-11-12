//! Known answers for the bytes `ph` serializes (`ph` is pinned to `=0.11.0`).
//!
//! `validate.rs` makes untrusted `MphfPublic` bytes safe by mirroring the exact layout that
//! `ph::phast::Function` and `ph::fmph::GOFunction` write, and `ph` evaluates them with unchecked reads. A
//! `ph` release that changes that layout (or the digest-to-position map) must therefore be reviewed
//! against `validate.rs`, not merged by a lockfile update. This test builds one function of each kind over
//! fixed keys and a fixed seed and compares the SHA-256 of the serialized function and of the whole
//! encoded `Public` with committed values, so any such change fails here.
use keyword_pir_core::{Adapter, BuildCtx, PayloadCodec, PlainSpace, Seed, VecKv, Wire};
use keyword_pir_mphf::{Mphf, MphfAlgo};
use sha2::{Digest, Sha256};

const M: u64 = 1000;
const LEN: usize = 4;
const SEED: u64 = 194;

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// (serialized function length, SHA-256 of the function, SHA-256 of the encoded `Public`).
fn observed(algo: MphfAlgo) -> (usize, String, String) {
    let kv = VecKv::new(
        LEN,
        (0..M)
            .map(|i| {
                (
                    format!("ph-layout-kat-{i}").into_bytes(),
                    (i as u32).to_le_bytes().to_vec(),
                )
            })
            .collect(),
    )
    .unwrap();
    let codec = PayloadCodec::new(
        16,
        u32::try_from(LEN).unwrap(),
        PlainSpace::pow2(9).unwrap(),
    )
    .unwrap();
    let enc = Mphf::new(algo, 16)
        .unwrap()
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(SEED)))
        .unwrap();
    (
        enc.public.function_bytes().len(),
        hex(&Sha256::digest(enc.public.function_bytes())),
        hex(&Sha256::digest(enc.public.to_bytes())),
    )
}

#[test]
fn phast_serialization_is_pinned() {
    assert_eq!(
        observed(MphfAlgo::Phast),
        (
            363,
            "c71d945c541e2c6c5c5bcf941a35d721ed02934ced11c58c01ec3b2a72d30552".to_string(),
            "0a1bbd66e12a0d5c58ad8d57bb6afc8b7fadcbe5c9d35465031b8ca40dcac923".to_string(),
        )
    );
}

#[test]
fn fmph_serialization_is_pinned() {
    assert_eq!(
        observed(MphfAlgo::Fmph),
        (
            288,
            "5795dbfcc4c50d8145f969b3ab7d3b4beee3108b457ff80e088c06539a04f193".to_string(),
            "7da9c0439cd5bb519237a794b189c17b3469030ad6a7b81b7a860a6a523d7e72".to_string(),
        )
    );
}
