//! `ficha.md` de cada máquina: alias, tipo de cada PDF y notas o averías.
//!
//! Formato (todo opcional):
//!
//! ```text
//! # Prensa 15
//! Alias: prensa quince, P15
//! Tipo hidraulico.pdf: hidráulico
//!
//! ## Averías conocidas
//! - No baja el cilindro: revisar Y12.
//!   (una línea con sangría sigue el punto anterior)
//! ```
//!
//! Cada punto de una lista (`-`, `*` o `+`) es una nota que se busca como un
//! resultado propio. El título de sección (`##`) va con la nota.

use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::tokens::normalizar;

pub const NOMBRE: &str = "ficha.md";

/// Un trozo de la ficha, en orden, para enseñarla entera.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "clase", rename_all = "lowercase")]
pub enum Bloque {
    Titulo { texto: String },
    Seccion { texto: String },
    Alias { alias: Vec<String> },
    Tipo { archivo: String, tipo: String },
    Nota { n: u64, texto: String },
    Parrafo { texto: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nota {
    /// Número de la nota en la ficha, desde 1.
    pub n: u64,
    /// Título de la sección en la que está, si lo hay.
    pub seccion: Option<String>,
    pub texto: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ficha {
    pub alias: Vec<String>,
    /// (archivo, tipo escrito), tal cual vienen en la ficha.
    pub tipos: Vec<(String, String)>,
    pub notas: Vec<Nota>,
    pub bloques: Vec<Bloque>,
}

impl Ficha {
    /// Lee `ficha.md` de la carpeta de una máquina, si existe.
    pub fn cargar(carpeta: &Path) -> Result<Option<Self>> {
        let ruta = carpeta.join(NOMBRE);
        if !ruta.is_file() {
            return Ok(None);
        }
        let texto = std::fs::read_to_string(&ruta)
            .with_context(|| format!("no se pudo leer {}", ruta.display()))?;
        Ok(Some(Self::leer(&texto)))
    }

    pub fn leer(texto: &str) -> Self {
        let mut f = Ficha::default();
        let mut seccion: Option<String> = None;
        // Punto de lista abierto: admite líneas con sangría que lo siguen
        let mut abierta = false;
        for linea in texto.lines() {
            let limpia = linea.trim();
            if limpia.is_empty() {
                abierta = false;
                continue;
            }
            let sangria = linea.starts_with([' ', '\t']);
            if abierta && sangria && punto(limpia).is_none() {
                let nota = f.notas.last_mut().expect("nota abierta");
                nota.texto.push(' ');
                nota.texto.push_str(limpia);
                if let Some(Bloque::Nota { texto, .. }) = f.bloques.last_mut() {
                    *texto = nota.texto.clone();
                }
                continue;
            }
            abierta = false;
            if let Some(t) = limpia.strip_prefix('#') {
                let nivel = 1 + t.chars().take_while(|c| *c == '#').count();
                let t = t.trim_start_matches('#').trim().to_string();
                if t.is_empty() {
                    continue;
                }
                if nivel == 1 {
                    f.bloques.push(Bloque::Titulo { texto: t });
                } else {
                    seccion = Some(t.clone());
                    f.bloques.push(Bloque::Seccion { texto: t });
                }
                continue;
            }
            // Los datos valen también escritos como punto de lista
            let dato = punto(limpia).unwrap_or(limpia);
            if let Some(alias) = valor_de(dato, "alias") {
                let nuevos: Vec<String> = alias
                    .split([',', ';'])
                    .map(str::trim)
                    .filter(|a| !a.is_empty())
                    .map(str::to_string)
                    .collect();
                f.alias.extend(nuevos.iter().cloned());
                f.bloques.push(Bloque::Alias { alias: nuevos });
                continue;
            }
            if let Some((archivo, tipo)) = linea_tipo(dato) {
                f.tipos.push((archivo.clone(), tipo.clone()));
                f.bloques.push(Bloque::Tipo { archivo, tipo });
                continue;
            }
            if let Some(texto) = punto(limpia) {
                let n = f.notas.len() as u64 + 1;
                f.notas.push(Nota {
                    n,
                    seccion: seccion.clone(),
                    texto: texto.to_string(),
                });
                f.bloques.push(Bloque::Nota {
                    n,
                    texto: texto.to_string(),
                });
                abierta = true;
                continue;
            }
            f.bloques.push(Bloque::Parrafo {
                texto: limpia.to_string(),
            });
        }
        f
    }

    /// Tipo escrito en la ficha para un archivo (ruta dentro de la carpeta de
    /// la máquina, `docs/hidraulico.pdf`). Vale la ruta o solo el nombre; da
    /// igual mayúsculas y acentos. Si valen las dos (`electrico.pdf` y
    /// `puller/electrico.pdf`), manda la ruta.
    pub fn tipo_de(&self, archivo: &str) -> Option<&str> {
        let ruta = normalizar(archivo);
        self.tipos
            .iter()
            .find(|(a, _)| normalizar(a) == ruta)
            .or_else(|| self.tipos.iter().find(|(a, _)| mismo_archivo(a, archivo)))
            .map(|(_, t)| t.as_str())
    }
}

/// ¿El archivo escrito en la ficha es el de esta ruta? Vale la ruta entera o
/// solo el nombre, sin distinguir mayúsculas ni acentos.
pub fn mismo_archivo(escrito: &str, ruta: &str) -> bool {
    let escrito = normalizar(escrito);
    let ruta = normalizar(ruta);
    escrito == ruta || ruta.rsplit('/').next() == Some(escrito.as_str())
}

/// Texto de un punto de lista (`- texto`, `* texto`, `+ texto`).
fn punto(linea: &str) -> Option<&str> {
    let resto = linea.strip_prefix(['-', '*', '+'])?;
    resto
        .starts_with([' ', '\t'])
        .then(|| resto.trim())
        .filter(|t| !t.is_empty())
}

/// `Clave: valor`, sin distinguir mayúsculas ni acentos en la clave.
fn valor_de<'a>(linea: &'a str, clave: &str) -> Option<&'a str> {
    let (antes, despues) = linea.split_once(':')?;
    (normalizar(antes.trim()) == clave).then(|| despues.trim())
}

/// `Tipo <archivo>: <tipo>`.
fn linea_tipo(linea: &str) -> Option<(String, String)> {
    let (antes, despues) = linea.rsplit_once(':')?;
    let antes = antes.trim();
    let (palabra, archivo) = antes.split_once(char::is_whitespace)?;
    let archivo = archivo.trim().trim_matches('`');
    let tipo = despues.trim();
    // Solo con un PDF: «Tipo de aceite: ISO 46» es una nota normal
    let es_pdf = normalizar(archivo).ends_with(".pdf");
    (normalizar(palabra) == "tipo" && es_pdf && !tipo.is_empty())
        .then(|| (archivo.to_string(), tipo.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EJEMPLO: &str = "# Prensa 15\n\
        Alias: prensa quince, P15 ; presse 15\n\
        Tipo hidraulico.pdf: hidráulico\n\
        - Tipo `docs/Manual P15.pdf`: manual\n\
        \n\
        Texto suelto.\n\
        \n\
        ## Averías conocidas\n\
        - No baja el cilindro: revisar Y12.\n  \
          Mirar también -KM3.\n\
        * Salta -Q2\n\
        \n\
        ## Notas\n\
        + Aceite cada 2000 h\n\
        - Tipo de aceite: ISO 46\n\
        -sin espacio no es punto\n";

    #[test]
    fn lee_alias_tipos_y_notas() {
        let f = Ficha::leer(EJEMPLO);
        assert_eq!(f.alias, ["prensa quince", "P15", "presse 15"]);
        assert_eq!(f.tipo_de("hidraulico.pdf"), Some("hidráulico"));
        assert_eq!(f.tipo_de("HIDRAULICO.PDF"), Some("hidráulico"));
        assert_eq!(f.tipo_de("docs/manual p15.pdf"), Some("manual"));
        assert_eq!(f.tipo_de("otro.pdf"), None);
        let notas: Vec<(u64, Option<&str>, &str)> = f
            .notas
            .iter()
            .map(|n| (n.n, n.seccion.as_deref(), n.texto.as_str()))
            .collect();
        assert_eq!(
            notas,
            [
                (
                    1,
                    Some("Averías conocidas"),
                    "No baja el cilindro: revisar Y12. Mirar también -KM3."
                ),
                (2, Some("Averías conocidas"), "Salta -Q2"),
                (3, Some("Notas"), "Aceite cada 2000 h"),
                (4, Some("Notas"), "Tipo de aceite: ISO 46"),
            ]
        );
        assert!(f.bloques.contains(&Bloque::Parrafo {
            texto: "Texto suelto.".into()
        }));
        assert!(f.bloques.contains(&Bloque::Parrafo {
            texto: "-sin espacio no es punto".into()
        }));
        assert_eq!(
            f.bloques[0],
            Bloque::Titulo {
                texto: "Prensa 15".into()
            }
        );
    }

    #[test]
    fn ficha_vacia() {
        assert_eq!(Ficha::leer(""), Ficha::default());
    }
}
