//! The Answer kernel (design 04 section 10.3): `matvec.rs` is LanePIR's kernel byte for byte.
//!
//! No other module touches kernel internals; `engine` makes exactly one `matvec_accumulate` call
//! per `answer`, cold `recover` and `prepare` (`recover_sum` makes one per merged instance).

#[cfg(feature = "fast-kernel")]
pub(crate) mod fast;
pub(crate) mod matvec;

#[cfg(test)]
mod tests {
    use super::matvec::matvec_rows_per_pass;

    /// The tall widths of this paper (`w = 235` and `w = 918` at `kappa = 9`, from
    /// `ibff-frodo`'s `matvec.rs` pins) take the dispatch arm the architecture's table predicts.
    /// They live here, not in the verbatim kernel file.
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn tall_widths_take_expected_arms_x86_64() {
        assert_eq!(matvec_rows_per_pass(235), 1);
        assert_eq!(matvec_rows_per_pass(918), 1);
    }

    #[test]
    #[cfg(not(target_arch = "x86_64"))]
    fn tall_widths_take_expected_arms_other() {
        assert_eq!(matvec_rows_per_pass(235), 8);
        assert_eq!(matvec_rows_per_pass(918), 2);
    }
}
