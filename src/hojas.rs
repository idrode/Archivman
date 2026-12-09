//! Título de cada hoja (sacado del cajetín) y qué hojas son listas o índices.
//!
//! Las etiquetas y las palabras de lista vienen de `config/hojas.txt`, que va
//! dentro del binario; si existe `~/.config/archivman/hojas.txt`, se usa ese.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::tokens::normalizar;

const POR_DEFECTO: &str = include_str!("../config/hojas.txt");
/// Un título más largo que esto no es un título sino texto suelto.
const MAX_TITULO: usize = 80;

#[derive(Debug, Clone)]
pub struct Hojas {
    /// Etiquetas normalizadas, de la más larga a la más corta.
    etiquetas: Vec<String>,
    /// Palabras de lista, normalizadas.
    listas: Vec<String>,
}

impl Hojas {
    /// La configuración que va dentro del programa.
    pub fn por_defecto() -> Self {
        Self::leer(POR_DEFECTO).expect("config/hojas.txt válido")
    }

    /// La del usuario si existe; si no, la de por defecto.
    pub fn cargar() -> Result<(Self, Option<PathBuf>)> {
        match ruta_usuario("hojas.txt") {
            Some(ruta) if ruta.is_file() => {
                let texto = std::fs::read_to_string(&ruta)
                    .with_context(|| format!("no se pudo leer {}", ruta.display()))?;
                let hojas = Self::leer(&texto).with_context(|| format!("en {}", ruta.display()))?;
                Ok((hojas, Some(ruta)))
            }
            _ => Ok((Self::por_defecto(), None)),
        }
    }

    /// Lee el formato de `hojas.txt`: secciones `[etiquetas]` y `[listas]`.
    pub fn leer(texto: &str) -> Result<Self> {
        let mut etiquetas = Vec::new();
        let mut listas = Vec::new();
        let mut en_listas = None; // None: aún sin sección
        for (n, linea) in texto.lines().enumerate() {
            let linea = linea.trim();
            if linea.is_empty() || linea.starts_with('#') {
                continue;
            }
            match (linea, en_listas) {
                ("[etiquetas]", _) => en_listas = Some(false),
                ("[listas]", _) => en_listas = Some(true),
                (_, Some(false)) => etiquetas.push(juntar(&normalizar(linea))),
                (_, Some(true)) => listas.push(juntar(&normalizar(linea))),
                (_, None) => bail!(
                    "línea {}: «{linea}» va antes de [etiquetas] o [listas]",
                    n + 1
                ),
            }
        }
        etiquetas.sort_by_key(|e| std::cmp::Reverse(e.len()));
        Ok(Self { etiquetas, listas })
    }

    /// Título de la hoja según el cajetín, si lo hay. Acepta la etiqueta y el
    /// valor en la misma línea (`Page Denomination : Motors`) o en líneas
    /// seguidas (`Page Denomination` y luego `: Motors`), como sale de pdftotext.
    pub fn titulo(&self, pagina: &str) -> Option<String> {
        let lineas: Vec<&str> = pagina
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        for (i, linea) in lineas.iter().enumerate() {
            let (antes, despues) = match linea.split_once(':') {
                Some((a, d)) => (a, Some(d)),
                None => (*linea, None),
            };
            let antes = juntar(&normalizar(antes));
            if !self.etiquetas.contains(&antes) {
                continue;
            }
            let valor = match despues {
                // «Etiqueta: valor» o «Etiqueta:» y el valor en la siguiente
                Some(d) if !d.trim().is_empty() => Some(d),
                Some(_) => lineas.get(i + 1).copied(),
                // «Etiqueta» y en la siguiente «: valor»
                None => lineas.get(i + 1).and_then(|s| s.strip_prefix(':')),
            };
            if let Some(t) = valor.and_then(limpiar_titulo) {
                return Some(t);
            }
        }
        None
    }

    /// ¿Es una hoja de lista o índice (cables, bornes, piezas, contenido)?
    pub fn es_lista(&self, titulo: &str) -> bool {
        let t = juntar(&normalizar(titulo));
        self.listas.iter().any(|p| t.contains(p.as_str()))
    }
}

/// Archivo de configuración del usuario: `~/.config/archivman/<nombre>`.
pub(crate) fn ruta_usuario(nombre: &str) -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))
        .map(|c| c.join("archivman").join(nombre))
}

/// Cada racha de espacios pasa a ser uno solo.
fn juntar(texto: &str) -> String {
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn limpiar_titulo(valor: &str) -> Option<String> {
    // El guion invisible de EPLAN rodeado de espacios hace de separador.
    let t = juntar(&valor.replace('\u{ad}', "-"));
    let t = t.trim_matches(|c: char| c == ':' || c.is_whitespace());
    let ok = t.chars().any(char::is_alphanumeric) && t.chars().count() <= MAX_TITULO;
    ok.then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titulo_eplan_en_lineas_seguidas() {
        let h = Hojas::por_defecto();
        let pagina = "Drawer\n:\n\nPage Denomination\n\n: Motors\n\nTitle : Press\n";
        assert_eq!(h.titulo(pagina).as_deref(), Some("Motors"));
    }

    #[test]
    fn titulo_en_la_misma_linea_y_en_otros_idiomas() {
        let h = Hojas::por_defecto();
        assert_eq!(
            h.titulo("x\nDENOMINACIÓN DE PÁGINA: Bomba principal\n")
                .as_deref(),
            Some("Bomba principal")
        );
        assert_eq!(
            h.titulo("Désignation du folio :\nPompe hydraulique\n")
                .as_deref(),
            Some("Pompe hydraulique")
        );
        assert_eq!(
            h.titulo("Page Denomination\n: Layout PLC \u{ad} Main Control Desk")
                .as_deref(),
            Some("Layout PLC - Main Control Desk")
        );
    }

    #[test]
    fn sin_etiqueta_no_hay_titulo() {
        let h = Hojas::por_defecto();
        assert_eq!(h.titulo("DENOMINATION\n11QM0\nMotors"), None);
        assert_eq!(h.titulo("Page Denomination\nMotors"), None);
        assert_eq!(h.titulo("Page Denomination\n:\n"), None);
        assert_eq!(h.titulo(""), None);
    }

    #[test]
    fn listas() {
        let h = Hojas::por_defecto();
        for t in [
            "Table of contents",
            "Cable Overview",
            "Interconnect diagram",
            "Parts List",
            "Índice",
            "Lista de bornes",
            "Nomenclature",
        ] {
            assert!(h.es_lista(t), "{t}");
        }
        for t in [
            "Motors",
            "PLC diagram",
            "Digital Input",
            "Layout PLC",
            "Rexroth Pump Control Unit",
        ] {
            assert!(!h.es_lista(t), "{t}");
        }
    }

    #[test]
    fn formato_del_archivo() {
        let h = Hojas::leer("# c\n[etiquetas]\nTítulo\n\n[listas]\nCables\n").unwrap();
        assert_eq!(h.etiquetas, ["titulo"]);
        assert!(h.es_lista("Lista de CABLES"));
        assert!(Hojas::leer("suelta\n[listas]\n").is_err());
    }
}
