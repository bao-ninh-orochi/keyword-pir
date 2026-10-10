//! The recipes of `recipes/*.toml`, embedded at compile time (D36): one source for the CLI, the bench and the
//! tests. Pins live in the files, so an embedded copy carries the pins of the commit it was built from; the bench
//! reads the files on disk when it writes pins.

use keyword_pir_recipe::{Recipe, RecipeError};

macro_rules! embed {
    ($($id:literal),* $(,)?) => {
        /// `(file stem, file text)` of every embedded recipe, in alphabetical order.
        pub const EMBEDDED: &[(&str, &str)] = &[
            $(($id, include_str!(concat!("../../../../recipes/", $id, ".toml")))),*
        ];
    };
}

embed!(
    "appb-servable",
    "chalamet-f",
    "chalamet-layout-f",
    "costs-table1",
    "dev-f",
    "dev-s",
    "expansion-figure",
    "hashlane-ribbon-f",
    "hashlane-ribbon-s",
    "ibff-f",
    "ibff-hom-f",
    "ibff-hom-s",
    "ibff-s",
    "kpir-hash-f",
    "kpir-hash-s",
    "kpir-index-s",
    "kpir-kvs-f",
    "kpir-kvs-s",
    "lanepir-f",
    "lanepir-s",
    "liang-mphf-f",
    "liang-mphf-s",
    "risepir-f",
    "risepir-s",
    "setup-times",
    "tiny-generic",
    "tiny-hom",
    "tiny-linear",
    "tiny-partite",
);

/// Parse every embedded recipe.
///
/// # Errors
/// The first [`RecipeError`], naming the recipe.
pub fn load_embedded() -> Result<Vec<Recipe>, RecipeError> {
    EMBEDDED
        .iter()
        .map(|(stem, text)| Recipe::parse_named(stem, text))
        .collect()
}

/// The text of the embedded recipe with this base id.
pub fn embedded_text(base: &str) -> Option<&'static str> {
    EMBEDDED.iter().find(|(s, _)| *s == base).map(|(_, t)| *t)
}
