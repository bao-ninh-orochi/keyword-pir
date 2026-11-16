//! The synthetic store of a run and the key parser.

use crate::Failure;
use keyword_pir_recipe::ResolvedRecipe;
use keyword_pir_zoo::SyntheticKv;

/// The synthetic store of a recipe: the bench's own (`le64(i)` keys, values from the recipe seed), so a recipe
/// names one store whichever tool builds it and the paper-scale pins are checked on the keys that wrote them.
///
/// # Errors
/// [`Failure`] (usage) when `m` or the value size does not fit in memory.
pub fn synthetic_store(r: &ResolvedRecipe) -> Result<SyntheticKv, Failure> {
    let m = usize::try_from(r.store.m).map_err(|_| Failure::usage("--m does not fit in memory"))?;
    let vb = usize::try_from(r.store.value_bytes.unwrap_or(0))
        .map_err(|_| Failure::usage("the value size does not fit in memory"))?;
    Ok(SyntheticKv::new(&r.seed, m, vb))
}

/// A key given on the command line: text, or `0x` (or `hex:`) and hex digits. `text:` forces text, so a text
/// key that starts with `0x` is written `text:0x...`. The present keys of the synthetic store are the 8-byte
/// little-endian indices, so key 7 is `0x0700000000000000`.
///
/// # Errors
/// [`Failure`] (usage) for a hex key with an odd number of digits or a non-hex digit.
pub fn parse_key(s: &str) -> Result<Vec<u8>, Failure> {
    if let Some(text) = s.strip_prefix("text:") {
        return Ok(text.as_bytes().to_vec());
    }
    let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("hex:")) else {
        return Ok(s.as_bytes().to_vec());
    };
    if hex.len() % 2 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::usage(
            "a hex key (0x... or hex:...) needs an even number of hex digits",
        ));
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&hex[i..i + 2], 16)
                .map_err(|_| Failure::usage("bad hex digit in the key"))
        })
        .collect()
}
