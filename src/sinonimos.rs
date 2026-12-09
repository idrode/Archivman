//! Sinónimos español/francés/inglés/italiano para la búsqueda
//! (bomba = pompe = pump = pompa).
//!
//! Vienen de `config/sinonimos.txt`, que va dentro del binario; si existe
//! `~/.config/archivman/sinonimos.txt`, se usa ese. Se aplican al buscar, no
//! al indexar, y nunca a referencias: solo a palabras de letras.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use crate::hojas::ruta_usuario;
use crate::tokens::normalizar;

const POR_DEFECTO: &str = include_str!("../config/sinonimos.txt");

#[derive(Debug, Clone, Default)]
pub struct Sinonimos {
    /// Palabra normalizada -> las demás de sus grupos, ordenadas.
    otras: HashMap<String, Vec<String>>,
}

/// ¿Es una palabra a la que se le pueden buscar sinónimos o erratas?
/// Solo letras: nada de cifras ni símbolos (`km3`, `x1:15`, `l/min`).
pub fn es_palabra(termino: &str) -> bool {
    !termino.is_empty() && termino.chars().all(char::is_alphabetic)
}

impl Sinonimos {
    /// Sin ningún sinónimo.
    pub fn ninguno() -> Self {
        Self::default()
    }

    /// Los que van dentro del programa.
    pub fn por_defecto() -> Self {
        Self::leer(POR_DEFECTO).expect("config/sinonimos.txt válido")
    }

    /// Los del usuario si existen; si no, los de por defecto.
    pub fn cargar() -> Result<(Self, Option<PathBuf>)> {
        match ruta_usuario("sinonimos.txt") {
            Some(ruta) if ruta.is_file() => {
                let texto = std::fs::read_to_string(&ruta)
                    .with_context(|| format!("no se pudo leer {}", ruta.display()))?;
                let s = Self::leer(&texto).with_context(|| format!("en {}", ruta.display()))?;
                Ok((s, Some(ruta)))
            }
            _ => Ok((Self::por_defecto(), None)),
        }
    }

    /// Un grupo por línea, separado por comas.
    pub fn leer(texto: &str) -> Result<Self> {
        let mut grupos: HashMap<String, BTreeSet<String>> = HashMap::new();
        for (n, linea) in texto.lines().enumerate() {
            let linea = linea.trim();
            if linea.is_empty() || linea.starts_with('#') {
                continue;
            }
            let mut grupo = BTreeSet::new();
            for p in linea.split(',') {
                let p = normalizar(p.trim());
                if p.is_empty() {
                    continue;
                }
                if !es_palabra(&p) {
                    bail!(
                        "línea {}: «{p}» no vale; solo palabras sueltas sin cifras ni símbolos",
                        n + 1
                    );
                }
                grupo.insert(p);
            }
            if grupo.len() < 2 {
                bail!("línea {}: un grupo necesita al menos dos palabras", n + 1);
            }
            for p in &grupo {
                grupos
                    .entry(p.clone())
                    .or_default()
                    .extend(grupo.iter().filter(|o| *o != p).cloned());
            }
        }
        Ok(Self {
            otras: grupos
                .into_iter()
                .map(|(p, o)| (p, o.into_iter().collect()))
                .collect(),
        })
    }

    /// Las otras palabras del grupo de `termino` (ya normalizado). Nada si es
    /// una referencia.
    pub fn de(&self, termino: &str) -> &[String] {
        if !es_palabra(termino) {
            return &[];
        }
        self.otras.get(termino).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grupos_sin_acentos_ni_mayusculas() {
        let s = Sinonimos::leer("# x\nBomba, POMPE, pump\n\nVálvula, valve\nbomba, impulsor\n")
            .unwrap();
        assert_eq!(s.de("bomba"), ["impulsor", "pompe", "pump"]);
        assert_eq!(s.de("pump"), ["bomba", "pompe"]);
        assert_eq!(s.de("valvula"), ["valve"]);
        assert!(s.de("motor").is_empty());
    }

    #[test]
    fn nunca_referencias() {
        assert!(Sinonimos::leer("km3, contactor").is_err());
        assert!(Sinonimos::leer("l/min, caudal").is_err());
        assert!(Sinonimos::leer("bomba hidráulica, pompe").is_err());
        assert!(Sinonimos::leer("solo").is_err());
        let s = Sinonimos::por_defecto();
        assert!(s.de("km3").is_empty());
        assert!(s.de("x1:15").is_empty());
    }

    #[test]
    fn por_defecto_valido() {
        let s = Sinonimos::por_defecto();
        assert!(s.de("bomba").contains(&"pump".to_string()));
        assert!(s.de("electrovanne").contains(&"electrovalvula".to_string()));
    }

    #[test]
    fn por_defecto_en_italiano() {
        let s = Sinonimos::por_defecto();
        let tiene = |p: &str, otra: &str| s.de(p).contains(&otra.to_string());
        assert!(tiene("pompa", "bomba"));
        assert!(tiene("pompa", "pump"));
        assert!(tiene("bomba", "pompa"));
        assert!(tiene("elettrovalvola", "electrovalvula"));
        assert!(tiene("electrovanne", "elettrovalvola"));
        assert!(tiene("contattore", "contactor"));
        assert!(tiene("portata", "caudal"));
        assert!(tiene("inverter", "variador"));
    }
}
