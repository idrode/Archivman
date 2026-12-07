//! Extracción de texto de los PDFs con `pdftotext` (poppler).

use std::io::ErrorKind;
use std::path::Path;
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

/// Texto de cada página de un PDF (la página 1 es el elemento 0).
pub fn paginas(pdf: &Path) -> Result<Vec<String>> {
    let salida = Command::new("pdftotext")
        .args(["-enc", "UTF-8", "-q"])
        .arg(pdf)
        .arg("-")
        .stdin(Stdio::null())
        .output()
        .context("no se pudo ejecutar `pdftotext`")?;
    if !salida.status.success() {
        bail!(
            "pdftotext falló ({}): {}",
            salida.status,
            String::from_utf8_lossy(&salida.stderr).trim()
        );
    }
    Ok(separar_paginas(&String::from_utf8_lossy(&salida.stdout)))
}

/// pdftotext termina cada página con un salto de página (\f).
fn separar_paginas(texto: &str) -> Vec<String> {
    let mut paginas: Vec<String> = texto.split('\u{c}').map(str::to_string).collect();
    if texto.ends_with('\u{c}') || texto.is_empty() {
        paginas.pop();
    }
    paginas
}

/// Una página sin letras ni cifras (normalmente escaneada).
pub fn sin_texto(pagina: &str) -> bool {
    !pagina.chars().any(char::is_alphanumeric)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separa_paginas_incluidas_las_vacias() {
        assert_eq!(separar_paginas("a\u{c}\u{c}b\n\u{c}"), ["a", "", "b\n"]);
        assert_eq!(separar_paginas("a\u{c}\u{c}"), ["a", ""]);
        assert!(separar_paginas("").is_empty());
    }
}
