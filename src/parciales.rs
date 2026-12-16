//! Búsqueda por trozos: lo que se lleva escrito de una referencia o de una
//! palabra (`KM3` por `11KM3`, `11Q` por `11QM0`, `bom` por `bomba`). Solo se
//! usa si lo escrito no sale entero en ningún plano de donde se busca.
//!
//! Un trozo empieza donde empieza una parte: al principio, tras un símbolo o
//! en un cambio de letras a cifras o al revés. `M3` no vale por `KM3` (es otro
//! aparato) ni `1KM3` por `11KM3`.

/// Cómo está lo escrito dentro de un término. De mejor a peor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Encaje {
    /// Con su número completo (`KM3` en `11KM3`) o, si acaba en letra, sin
    /// más condiciones (`KM` en `11KM3`, `bom` en `bomba`).
    Entero,
    /// El número sigue: `KM1` en `KM12`. Vale mientras se escribe, si no hay
    /// ninguno con el número completo.
    Sigue,
}

/// Cómo encaja lo escrito en un término del índice (los dos normalizados).
/// Un número solo está dentro de demasiadas cosas: únicamente vale como el
/// principio de una referencia (`11` en `11KM3`, nunca en `X1:11`).
pub fn encaje(escrito: &str, termino: &str) -> Option<Encaje> {
    if !escrito.chars().any(char::is_alphabetic) {
        let sigue = termino.strip_prefix(escrito)?.chars().next()?;
        return sigue.is_alphabetic().then_some(Encaje::Entero);
    }
    let primera = escrito.chars().next()?;
    let ultima = escrito.chars().next_back()?;
    termino
        .match_indices(escrito)
        .filter(|(i, _)| {
            termino[..*i]
                .chars()
                .next_back()
                .is_none_or(|antes| !misma_parte(antes, primera))
        })
        .map(|(i, _)| match termino[i + escrito.len()..].chars().next() {
            Some(c) if c.is_numeric() && ultima.is_numeric() => Encaje::Sigue,
            _ => Encaje::Entero,
        })
        .min()
}

/// ¿Dos caracteres seguidos son de la misma parte (letras o cifras)?
fn misma_parte(a: char, b: char) -> bool {
    (a.is_alphabetic() && b.is_alphabetic()) || (a.is_numeric() && b.is_numeric())
}

#[cfg(test)]
mod tests {
    use super::Encaje::*;
    use super::*;

    #[test]
    fn referencia_sin_el_numero_de_hoja() {
        assert_eq!(encaje("km3", "11km3"), Some(Entero));
        assert_eq!(encaje("km", "11km3"), Some(Entero));
        assert_eq!(encaje("km3", "11km3:a1"), Some(Entero));
        assert_eq!(encaje("km3", "11km30"), Some(Sigue));
        assert_eq!(encaje("q1", "%q1.2"), Some(Entero));
    }

    #[test]
    fn segun_se_escribe() {
        for escrito in ["11q", "11qm", "11qm0"] {
            assert_eq!(encaje(escrito, "11qm0"), Some(Entero), "{escrito}");
        }
        assert_eq!(encaje("11qm1", "11qm12"), Some(Sigue));
        assert_eq!(encaje("bom", "bomba"), Some(Entero));
    }

    #[test]
    fn solo_desde_el_principio_de_una_parte() {
        assert_eq!(encaje("m3", "km3"), None);
        assert_eq!(encaje("1km3", "11km3"), None);
        assert_eq!(encaje("omba", "bomba"), None);
        assert_eq!(encaje("km3", "km4"), None);
        // Vale la mejor de las veces que sale
        assert_eq!(encaje("km3", "km30/km3"), Some(Entero));
    }

    #[test]
    fn numero_solo_al_principio_de_una_referencia() {
        assert_eq!(encaje("11", "11km3"), Some(Entero));
        for termino in ["x1:11", "km11", "111km3", "11.2", "11"] {
            assert_eq!(encaje("11", termino), None, "{termino}");
        }
    }
}
