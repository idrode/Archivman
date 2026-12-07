//! Búsqueda en el índice. Fase 1.

use std::path::Path;

use anyhow::Result;

pub fn ejecutar(data: &Path, consulta: &str) -> Result<()> {
    tracing::warn!(
        "search: sin implementar todavía (consulta {consulta:?}, datos en {})",
        data.display()
    );
    Ok(())
}
