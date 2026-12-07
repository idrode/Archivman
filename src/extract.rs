//! Extracción de texto de los PDFs con `pdftotext` (poppler).

use std::io::ErrorKind;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// Comprueba que `pdftotext` está instalado y se puede ejecutar.
pub fn comprobar_pdftotext() -> Result<()> {
    match Command::new("pdftotext")
        .arg("-v")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => bail!(
            "no se encuentra `pdftotext`. Instálalo con:\n\
             \x20 echo \"app-text/poppler utils\" | sudo tee /etc/portage/package.use/poppler\n\
             \x20 sudo emerge --ask app-text/poppler"
        ),
        Err(e) => Err(e).context("no se pudo ejecutar `pdftotext`"),
    }
}
