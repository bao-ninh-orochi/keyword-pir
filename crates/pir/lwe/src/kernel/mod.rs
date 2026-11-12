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
    use crate::answer_rows_per_pass;

    /// Assert the dispatch arm of `width` through the kernel's own function and through the public
    /// `answer_rows_per_pass` the benches record.
    #[track_caller]
    fn arm(width: usize, want: usize) {
        assert_eq!(matvec_rows_per_pass(width), want, "matvec arm of {width}");
        assert_eq!(answer_rows_per_pass(width), want, "public arm of {width}");
    }

    /// The tall widths of this paper (`w = 235` and `w = 918` at `kappa = 9`, from
    /// `ibff-frodo`'s `matvec.rs` pins) take the dispatch arm the architecture's table predicts.
    /// They live here, not in the verbatim kernel file.
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn tall_widths_take_expected_arms_x86_64() {
        arm(235, 1);
        arm(918, 1);
    }

    #[test]
    #[cfg(not(target_arch = "x86_64"))]
    fn tall_widths_take_expected_arms_other() {
        arm(235, 8);
        arm(918, 2);
    }

    /// The `omega` values the AWS run uses (D118, D111): `192` (`kpir-hash-f@256`, kappa 11), `212`
    /// and `826` (`w` of `lanepir-f`/`risepir-f` at kappa 10), `848` and `3304` (their `omega`), and
    /// `18095` and `41310` (`kpir-index-s`). They fall in the same arms as the widths of the LanePIR
    /// paper (`940`, `3672`, `15510`, `30294`, no longer run widths), and this pins that.
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn run_widths_take_expected_arms_x86_64() {
        for width in [192, 212, 235, 826, 848, 918, 3304] {
            arm(width, 1);
        }
        for width in [15510, 18095, 30294, 41310] {
            arm(width, 8);
        }
    }

    #[test]
    #[cfg(not(target_arch = "x86_64"))]
    fn run_widths_take_expected_arms_other() {
        for width in [192, 212, 235] {
            arm(width, 8);
        }
        for width in [826, 848, 918] {
            arm(width, 2);
        }
        for width in [3304, 15510, 18095, 30294, 41310] {
            arm(width, 1);
        }
    }

    /// Both sides of every dispatch boundary, so moving a boundary by one fails a test
    /// (`matvec_rows_per_pass_is_a_valid_power_of_two_or_zero` in the verbatim file only checks the
    /// reported factor is a small power of two).
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn dispatch_boundaries_x86_64() {
        for (width, want) in [
            (0, 0),
            (1, 16),
            (128, 16),
            (129, 1),
            (256, 1),
            (257, 1),
            (512, 1),
            (513, 1),
            (1024, 1),
            (1025, 1),
            (4096, 1),
            (4097, 8),
        ] {
            arm(width, want);
        }
    }

    #[test]
    #[cfg(not(target_arch = "x86_64"))]
    fn dispatch_boundaries_other() {
        for (width, want) in [
            (0, 0),
            (1, 16),
            (128, 16),
            (129, 8),
            (256, 8),
            (257, 4),
            (512, 4),
            (513, 2),
            (1024, 2),
            (1025, 1),
            (4096, 1),
            (4097, 1),
        ] {
            arm(width, want);
        }
    }
}
