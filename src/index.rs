//! Indexado de los PDFs (una página = un documento). Fase 1.

use std::path::Path;

use anyhow::Result;

use crate::extract;

pub fn ejecutar(data: &Path) -> Result<()> {
    extract::comprobar_pdftotext()?;
    tracing::warn!(
        "index: sin implementar todavía (datos en {})",
        data.display()
    );
    Ok(())
}
