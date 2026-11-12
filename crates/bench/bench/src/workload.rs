//! The bench's synthetic workload is the zoo's, shared with the CLI (`keyword-pir run` builds the same store
//! under the same recipe): present keys `le64(i)`, absent keys `le64(m + j)`, values from the recipe seed.

pub use keyword_pir_zoo::workload::{
    MaterializedKv, SyntheticKv, VALUE_DOMAIN, absent_key_bytes, key_bytes,
};
