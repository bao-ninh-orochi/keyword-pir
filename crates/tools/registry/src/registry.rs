//! The [`Registry`]: an explicit aggregator of entries (D32). Nothing is collected at link time; each plugin's
//! `register` function adds its entries, so the content is deterministic and identical in tests and the CLI.
use crate::entry::{AdapterEntry, CompilerEntry, ConstructionEntry, PirEntry};
use keyword_pir_core::{ConstructionKind, Error, Result};

/// A zoo recipe's triple, so the matrix can tell `ok` (a recipe exists) from `ok*` (valid, no recipe).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZooEntry {
    /// Recipe id, e.g. `ibff-hom-f`.
    pub recipe: String,
    /// Construction.
    pub construction: ConstructionKind,
    /// PIR id.
    pub pir: String,
    /// Canonical spelling of the adapter expression.
    pub expr: String,
}

/// All entries. Ids are unique within the PIR namespace and, together, within the adapter and compiler namespace
/// (an adapter expression names one or the other).
#[derive(Clone, Debug, Default)]
pub struct Registry {
    pirs: Vec<PirEntry>,
    adapters: Vec<AdapterEntry>,
    compilers: Vec<CompilerEntry>,
    constructions: Vec<ConstructionEntry>,
    zoo: Vec<ZooEntry>,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Registry::default()
    }

    fn expr_id_taken(&self, id: &str) -> bool {
        self.adapters.iter().any(|e| e.meta.id == id)
            || self.compilers.iter().any(|e| e.meta.id == id)
    }

    /// Add a PIR.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for a duplicate id.
    pub fn register_pir(&mut self, e: PirEntry) -> Result<()> {
        if self.pir(e.meta.id).is_some() {
            return Err(Error::invalid(format!("duplicate PIR id `{}`", e.meta.id)));
        }
        self.pirs.push(e);
        Ok(())
    }

    /// Add a leaf adapter.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for a duplicate id.
    pub fn register_adapter(&mut self, e: AdapterEntry) -> Result<()> {
        if self.expr_id_taken(e.meta.id) {
            return Err(Error::invalid(format!(
                "duplicate adapter or compiler id `{}`",
                e.meta.id
            )));
        }
        self.adapters.push(e);
        Ok(())
    }

    /// Add a compiler.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for a duplicate id.
    pub fn register_compiler(&mut self, e: CompilerEntry) -> Result<()> {
        if self.expr_id_taken(e.meta.id) {
            return Err(Error::invalid(format!(
                "duplicate adapter or compiler id `{}`",
                e.meta.id
            )));
        }
        self.compilers.push(e);
        Ok(())
    }

    /// Add a construction.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for a second entry of one kind.
    pub fn register_construction(&mut self, e: ConstructionEntry) -> Result<()> {
        if self.construction(e.kind).is_some() {
            return Err(Error::invalid(format!(
                "duplicate construction `{}`",
                e.meta.id
            )));
        }
        self.constructions.push(e);
        Ok(())
    }

    /// Add a zoo triple. The expression is given in its canonical spelling.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for a PIR id that is not registered, an empty expression, or a triple that is
    /// already there.
    pub fn register_zoo(
        &mut self,
        recipe: &str,
        construction: ConstructionKind,
        pir: &str,
        expr: &str,
    ) -> Result<()> {
        if self.pir(pir).is_none() {
            return Err(Error::invalid(format!(
                "zoo recipe `{recipe}` names the unregistered PIR `{pir}`"
            )));
        }
        if expr.trim().is_empty() {
            return Err(Error::invalid(format!(
                "zoo recipe `{recipe}` has an empty adapter expression"
            )));
        }
        if self
            .zoo
            .iter()
            .any(|z| z.construction == construction && z.pir == pir && z.expr == expr)
        {
            return Err(Error::invalid(format!(
                "duplicate zoo triple ({construction:?}, `{pir}`, `{expr}`) of recipe `{recipe}`"
            )));
        }
        self.zoo.push(ZooEntry {
            recipe: recipe.to_string(),
            construction,
            pir: pir.to_string(),
            expr: expr.to_string(),
        });
        Ok(())
    }

    /// A PIR by id.
    pub fn pir(&self, id: &str) -> Option<&PirEntry> {
        self.pirs.iter().find(|e| e.meta.id == id)
    }

    /// A leaf adapter by id.
    pub fn adapter(&self, id: &str) -> Option<&AdapterEntry> {
        self.adapters.iter().find(|e| e.meta.id == id)
    }

    /// A compiler by id.
    pub fn compiler(&self, id: &str) -> Option<&CompilerEntry> {
        self.compilers.iter().find(|e| e.meta.id == id)
    }

    /// A construction by kind.
    pub fn construction(&self, kind: ConstructionKind) -> Option<&ConstructionEntry> {
        self.constructions.iter().find(|e| e.kind == kind)
    }

    /// PIRs sorted by id.
    pub fn pirs(&self) -> Vec<&PirEntry> {
        let mut v: Vec<_> = self.pirs.iter().collect();
        v.sort_by_key(|e| e.meta.id);
        v
    }

    /// Leaf adapters sorted by id.
    pub fn adapters(&self) -> Vec<&AdapterEntry> {
        let mut v: Vec<_> = self.adapters.iter().collect();
        v.sort_by_key(|e| e.meta.id);
        v
    }

    /// Compilers sorted by id.
    pub fn compilers(&self) -> Vec<&CompilerEntry> {
        let mut v: Vec<_> = self.compilers.iter().collect();
        v.sort_by_key(|e| e.meta.id);
        v
    }

    /// Constructions in registration order.
    pub fn constructions(&self) -> &[ConstructionEntry] {
        &self.constructions
    }

    /// The zoo triples.
    pub fn zoo(&self) -> &[ZooEntry] {
        &self.zoo
    }
}
