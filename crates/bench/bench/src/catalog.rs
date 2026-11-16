//! The recipes the bench works on: loaded from a directory (the repository's `recipes/`, where `pins` writes) or
//! from the copy embedded in `keyword-pir-zoo`, selected by variant id, tag or table, and rescaled for the dev
//! and tiny runs.

use std::path::{Path, PathBuf};

use keyword_pir_recipe::{Recipe, ResolvedRecipe, Sweep, VariantId};

use crate::error::BenchError;

/// The dev (smoke) scale (`docs/bench.md`): `m = 8192`, 32-byte values.
pub const DEV_M: u64 = 8_192;
/// Value size of the dev scale.
pub const DEV_VALUE_BYTES: u32 = 32;

/// The single Table II variant that the recipe's `tables` superset includes but VM A does not run (`REPRODUCIBILITY.md`, section 3).
pub const T2_EXCLUDE: &str = "lanepir-f@1024";

/// A recipe file with the text it was read from.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Parsed recipe.
    pub recipe: Recipe,
    /// The file text (pins are patched into it).
    pub text: String,
    /// The file on disk, when loaded from a directory.
    pub path: Option<PathBuf>,
}

/// All recipes, sorted by base id.
#[derive(Debug, Clone)]
pub struct Catalog {
    entries: Vec<Entry>,
}

/// One variant of one recipe, resolved at the recipe's own scale.
#[derive(Debug, Clone)]
pub struct Variant {
    /// Index into the catalog.
    pub entry: usize,
    /// The variant id.
    pub id: VariantId,
    /// The resolved recipe.
    pub resolved: ResolvedRecipe,
}

/// Which variants a subcommand works on. An empty selection means "every keyword variant tagged `paper`".
#[derive(Debug, Clone, Default)]
pub struct Selection {
    /// Variant ids or base ids (a base id means every variant of it).
    pub recipes: Vec<String>,
    /// Keep recipes carrying any of these tags.
    pub tags: Vec<String>,
    /// Keep recipes listing any of these tables (`II`, `III`, `setup`, `fig-expansion` or `2`, `3`).
    pub tables: Vec<String>,
}

/// The scale a run uses: the recipe's own, the dev scale, or an explicit one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scale {
    /// Use the dev scale (`m = 8192`, 32-byte values) unless overridden.
    pub dev: bool,
    /// Override `m`.
    pub m: Option<u64>,
    /// Override the value size.
    pub value_bytes: Option<u32>,
}

impl Scale {
    /// True if this scale changes the recipe at all.
    #[must_use]
    pub fn is_scaled(&self) -> bool {
        self.dev || self.m.is_some() || self.value_bytes.is_some()
    }

    /// The recipe at this scale. The recipe's pins apply only when nothing changed (the recipe hash is the
    /// recipe's own, see `PinStore::in_recipe`); any rescaled run, including a value size alone, has its pins in
    /// the results-directory cache.
    ///
    /// # Errors
    /// [`BenchError::Recipe`] for `m = 0`.
    pub fn apply(&self, r: &ResolvedRecipe) -> Result<ResolvedRecipe, BenchError> {
        if !self.is_scaled() {
            return Ok(r.clone());
        }
        let m = self.m.or(self.dev.then_some(DEV_M));
        let mut out = r.clone();
        if let Some(vb) = self.value_bytes.or(self.dev.then_some(DEV_VALUE_BYTES)) {
            if out.store.value_bytes.is_some() {
                out.store.value_bytes = Some(vb);
            }
        }
        // `with_store_m` recomputes the recipe hash, which covers the value size too.
        out = out.with_store_m(m.unwrap_or(out.store.m))?;
        Ok(out)
    }
}

impl Catalog {
    /// Load every `*.toml` of `dir`; if `dir` is `None` or does not exist, the embedded recipes.
    ///
    /// # Errors
    /// [`BenchError::Io`] for an unreadable directory, [`BenchError::Recipe`] for an invalid recipe.
    pub fn load(dir: Option<&Path>) -> Result<Self, BenchError> {
        let mut entries = Vec::new();
        match dir.filter(|d| d.is_dir()) {
            Some(dir) => {
                let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
                    .map_err(|e| BenchError::io(format!("read {}", dir.display()), &e))?
                    .map(|e| {
                        e.map(|e| e.path())
                            .map_err(|e| BenchError::io(format!("list {}", dir.display()), &e))
                    })
                    .collect::<Result<Vec<PathBuf>, BenchError>>()?
                    .into_iter()
                    .filter(|p| p.extension().is_some_and(|x| x == "toml"))
                    .collect();
                files.sort();
                for path in files {
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default()
                        .to_string();
                    let text = std::fs::read_to_string(&path)
                        .map_err(|e| BenchError::io(format!("read {}", path.display()), &e))?;
                    let recipe = Recipe::parse_named(&stem, &text)?;
                    entries.push(Entry {
                        recipe,
                        text,
                        path: Some(path),
                    });
                }
            }
            None => {
                for (stem, text) in keyword_pir_zoo::EMBEDDED {
                    entries.push(Entry {
                        recipe: Recipe::parse_named(stem, text)?,
                        text: (*text).to_string(),
                        path: None,
                    });
                }
            }
        }
        Ok(Self { entries })
    }

    /// The entries in base-id order.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn index_of(&self, base: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.recipe.base_id() == base)
    }

    /// Resolve `text`: a variant id (`lanepir-s@256`, `kpir-kvs-f@1024,d4` or `…;d4`) or a bare base id (its
    /// default variant).
    ///
    /// # Errors
    /// [`BenchError::UnknownRecipe`] when no recipe or variant matches.
    pub fn find(&self, text: &str) -> Result<Variant, BenchError> {
        let unknown = || BenchError::UnknownRecipe {
            name: text.to_string(),
        };
        let text = keyword_pir_recipe::result::csv_unfield(text);
        let base = text.split('@').next().unwrap_or_default();
        let entry = self.index_of(base).ok_or_else(unknown)?;
        let recipe = &self.entries[entry].recipe;
        let id = recipe.find_variant(&text).map_err(|_| unknown())?.clone();
        let resolved = recipe.resolve(&id)?;
        Ok(Variant {
            entry,
            id,
            resolved,
        })
    }

    /// Every variant of the entry.
    ///
    /// # Errors
    /// [`BenchError::Recipe`] if a variant fails to resolve.
    pub fn variants_of(&self, entry: usize) -> Result<Vec<Variant>, BenchError> {
        let recipe = &self.entries[entry].recipe;
        recipe
            .variants()
            .iter()
            .map(|id| {
                Ok(Variant {
                    entry,
                    id: id.clone(),
                    resolved: recipe.resolve(id)?,
                })
            })
            .collect()
    }

    /// The keyword variants (no sweeps) chosen by `sel`, in catalog order.
    ///
    /// # Errors
    /// [`BenchError::UnknownRecipe`] for a name that matches nothing.
    pub fn select(&self, sel: &Selection) -> Result<Vec<Variant>, BenchError> {
        let mut out = Vec::new();
        if !sel.recipes.is_empty() {
            if !sel.tags.is_empty() || !sel.tables.is_empty() {
                return Err(BenchError::InvalidArgs {
                    what:
                        "--recipe names its variants; it cannot be combined with --tag or --tables"
                            .into(),
                });
            }
            for name in &sel.recipes {
                let text = keyword_pir_recipe::result::csv_unfield(name);
                if text.contains('@') {
                    out.push(self.find(&text)?);
                } else {
                    let entry = self
                        .index_of(&text)
                        .ok_or_else(|| BenchError::UnknownRecipe { name: name.clone() })?;
                    out.extend(self.variants_of(entry)?);
                }
            }
            return Ok(out);
        }
        for (i, e) in self.entries.iter().enumerate() {
            let tags = &e.recipe_tags();
            let is_sweep = e.is_sweep();
            if is_sweep {
                continue;
            }
            let tag_ok = if sel.tags.is_empty() {
                tags.iter().any(|t| t == "paper")
            } else {
                sel.tags.iter().any(|t| tags.contains(t))
            };
            let table_ok = sel.tables.is_empty() || {
                let tables = e.tables();
                sel.tables
                    .iter()
                    .any(|t| tables.iter().any(|x| table_matches(x, t)))
            };
            if tag_ok && table_ok {
                out.extend(self.variants_of(i)?);
            }
        }
        Ok(out)
    }

    /// The sweep recipe with this base id.
    ///
    /// # Errors
    /// [`BenchError::UnknownRecipe`] if there is none.
    pub fn sweep(&self, base: &str) -> Result<Sweep, BenchError> {
        let entry = self
            .index_of(base)
            .ok_or_else(|| BenchError::UnknownRecipe {
                name: base.to_string(),
            })?;
        let r = self.entries[entry].recipe.resolve_default()?;
        r.sweep.ok_or_else(|| BenchError::UnknownRecipe {
            name: format!("{base} (not a sweep)"),
        })
    }
}

fn table_matches(recipe_table: &str, wanted: &str) -> bool {
    let w = wanted.to_ascii_lowercase();
    let r = recipe_table.to_ascii_lowercase();
    r == w
        || matches!(
            (r.as_str(), w.as_str()),
            ("ii", "2" | "t2") | ("iii", "3" | "t3")
        )
}

impl Entry {
    fn resolved_default(&self) -> Option<ResolvedRecipe> {
        self.recipe.resolve_default().ok()
    }

    fn recipe_tags(&self) -> Vec<String> {
        self.resolved_default().map(|r| r.tags).unwrap_or_default()
    }

    fn tables(&self) -> Vec<String> {
        self.resolved_default()
            .map(|r| r.tables)
            .unwrap_or_default()
    }

    fn is_sweep(&self) -> bool {
        self.resolved_default().is_some_and(|r| r.sweep.is_some())
    }
}

/// Which table tag (`t2`, `t3`, `setup`, `dev`) a run of this recipe belongs to: `dev` for a rescaled run,
/// else `KWPIR_TABLE` if the reproduce step set it, else the first table the recipe feeds. A `KWPIR_TABLE` that
/// is not one of those tags (a typo, or `exp`, which only the sweeps use), or that names a table for a recipe
/// that feeds none (a `t2` left exported in the shell next to `dev-s`), is an error, not a tag (F-BENA-30).
///
/// # Errors
/// [`BenchError::InvalidArgs`] for such a `KWPIR_TABLE`.
pub fn table_tag(env_table: &str, r: &ResolvedRecipe, scaled: bool) -> Result<String, BenchError> {
    if scaled {
        return Ok("dev".to_string());
    }
    if !env_table.is_empty() {
        return match env_table {
            "dev" => Ok("dev".to_string()),
            "t2" | "t3" | "setup" if !r.tables.is_empty() => Ok(env_table.to_string()),
            "t2" | "t3" | "setup" => Err(BenchError::InvalidArgs {
                what: format!(
                    "KWPIR_TABLE={env_table}, but {} feeds no table of the paper",
                    r.variant
                ),
            }),
            other => Err(BenchError::InvalidArgs {
                what: format!("KWPIR_TABLE={other} is not t2, t3, setup or dev"),
            }),
        };
    }
    for t in &r.tables {
        match t.as_str() {
            "II" => return Ok("t2".into()),
            "III" => return Ok("t3".into()),
            "setup" => return Ok("setup".into()),
            "fig-expansion" => return Ok("exp".into()),
            _ => {}
        }
    }
    Ok("dev".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_finds_variants_and_bare_ids() {
        let c = Catalog::load(None).unwrap();
        let v = c.find("lanepir-s@256").unwrap();
        assert_eq!(v.id.to_string(), "lanepir-s@256");
        let d4 = c.find("kpir-kvs-f@1024;d4").unwrap();
        assert_eq!(d4.id.to_string(), "kpir-kvs-f@1024,d4");
        assert_eq!(c.find("lanepir-f").unwrap().id.to_string(), "lanepir-f@256");
        assert!(c.find("nope@1").is_err());
        assert!(c.find("lanepir-s@7").is_err());
    }

    /// F-BENA-30 (3): `--recipe` names variants, so a `--tag` or `--tables` beside it is refused, not ignored.
    #[test]
    fn a_recipe_with_a_tag_or_a_table_filter_is_refused() {
        let c = Catalog::load(None).unwrap();
        let named = |tags: &[&str], tables: &[&str]| Selection {
            recipes: vec!["dev-s".into()],
            tags: tags.iter().map(|t| (*t).to_string()).collect(),
            tables: tables.iter().map(|t| (*t).to_string()).collect(),
        };
        assert!(c.select(&named(&[], &[])).is_ok());
        assert!(c.select(&named(&["paper"], &[])).is_err());
        assert!(c.select(&named(&[], &["2"])).is_err());
    }

    #[test]
    fn default_selection_is_the_paper_keyword_variants() {
        let c = Catalog::load(None).unwrap();
        let v = c.select(&Selection::default()).unwrap();
        assert!(v.iter().all(|x| x.resolved.sweep.is_none()));
        assert!(
            v.iter()
                .all(|x| x.resolved.tags.iter().any(|t| t == "paper"))
        );
        let t3 = c
            .select(&Selection {
                tables: vec!["3".into()],
                ..Selection::default()
            })
            .unwrap();
        assert!(t3.iter().any(|x| x.id.to_string() == "risepir-f@1024"));
        // `chalamet-f` is not a row of the final paper (F-TOOLB-16): the default selection leaves it out,
        // and it stays reachable by its own tag for the report's drift pair
        assert!(
            t3.iter()
                .all(|x| !x.id.to_string().starts_with("chalamet-f@"))
        );
        let by_tag = c
            .select(&Selection {
                tags: vec!["table3".into()],
                ..Selection::default()
            })
            .unwrap();
        assert!(by_tag.iter().any(|x| x.id.to_string() == "chalamet-f@1024"));
        // the default selection holds KPIR^hash, a row of the final Table II
        let all = c.select(&Selection::default()).unwrap();
        assert!(all.iter().any(|x| x.id.to_string() == "kpir-hash-s@256"));
        assert!(
            all.iter()
                .all(|x| !x.id.to_string().starts_with("hashlane-ribbon"))
        );
    }

    #[test]
    fn the_dev_scale_rescales_m_and_value_size() {
        let c = Catalog::load(None).unwrap();
        let v = c.find("lanepir-f@1024").unwrap();
        let s = Scale {
            dev: true,
            ..Scale::default()
        }
        .apply(&v.resolved)
        .unwrap();
        assert_eq!(
            (s.store.m, s.store.value_bytes),
            (DEV_M, Some(DEV_VALUE_BYTES))
        );
        assert!(!s.is_paper_scale());
        let same = Scale::default().apply(&v.resolved).unwrap();
        assert!(same.is_paper_scale());
        let m = Scale {
            m: Some(1_000),
            ..Scale::default()
        }
        .apply(&v.resolved)
        .unwrap();
        assert_eq!((m.store.m, m.store.value_bytes), (1_000, Some(1024)));
    }

    #[test]
    fn table_tag_follows_scale_env_and_recipe() {
        let c = Catalog::load(None).unwrap();
        let v = c.find("lanepir-s@256").unwrap().resolved;
        assert_eq!(table_tag("", &v, true).unwrap(), "dev");
        assert_eq!(table_tag("t3", &v, false).unwrap(), "t3");
        assert_eq!(table_tag("", &v, false).unwrap(), "t2");
    }

    /// F-BENA-30 (4): a typo, a table of a recipe that feeds none, and `exp` on a keyword run are errors; a
    /// rescaled run is `dev` whatever the shell exports, as before.
    #[test]
    fn a_stale_or_mistyped_table_variable_is_an_error() {
        let c = Catalog::load(None).unwrap();
        let paper = c.find("lanepir-s@256").unwrap().resolved;
        let dev_recipe = c.find("dev-s@32").unwrap().resolved;
        assert!(dev_recipe.tables.is_empty());
        for bad in ["t4", "exp", "T2"] {
            assert!(table_tag(bad, &paper, false).is_err(), "{bad}");
        }
        let e = table_tag("t2", &dev_recipe, false).unwrap_err().to_string();
        assert!(
            e.contains("KWPIR_TABLE=t2") && e.contains("dev-s@32"),
            "{e}"
        );
        assert_eq!(table_tag("dev", &dev_recipe, false).unwrap(), "dev");
        assert_eq!(table_tag("t2", &dev_recipe, true).unwrap(), "dev");
    }

    /// The archived paper run's rows keep their tags: every row of `results/aws-20261011` is a `t2` or `setup`
    /// row of a recipe that feeds a table, so its `KWPIR_TABLE` would still be accepted.
    #[test]
    fn the_archived_tags_are_still_accepted() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../results/aws-20261011");
        let c = Catalog::load(None).unwrap();
        let mut seen = 0;
        for f in [
            "kwpir-a/aws-answer/answer.csv",
            "kwpir-a/aws-setup-256/setup.csv",
            "kwpir-b/aws-setup-1024/setup.csv",
        ] {
            let text = std::fs::read_to_string(root.join(f)).unwrap();
            let mut lines = text.lines();
            let header: Vec<&str> = lines.next().unwrap().split(',').collect();
            let at = |name: &str| header.iter().position(|h| *h == name).unwrap();
            for line in lines {
                let cells: Vec<&str> = line.split(',').collect();
                let v = c.find(cells[at("variant")]).unwrap().resolved;
                let tag = cells[at("table")];
                assert_eq!(
                    table_tag(tag, &v, false).unwrap(),
                    tag,
                    "{f}: {}",
                    v.variant
                );
                seen += 1;
            }
        }
        assert_eq!(seen, 26 + 39 + 39);
    }
}
