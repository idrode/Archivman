//! Tolerancia a erratas: para una palabra que no está en ningún plano, la
//! palabra del índice más parecida.
//!
//! Solo palabras de letras (nunca referencias) de 5 letras o más: con 5 a 7
//! letras se admite 1 error; con 8 o más, 2. Un error es una letra de más,
//! de menos, cambiada o dos seguidas cambiadas de sitio (`pmup` -> `pump`).

use crate::sinonimos::es_palabra;

/// Errores que se admiten en una palabra de `letras` letras.
pub fn errores_admitidos(letras: usize) -> usize {
    match letras {
        0..=4 => 0,
        5..=7 => 1,
        _ => 2,
    }
}

/// Distancia de edición con trasposiciones (Damerau, versión OSA), cortando
/// en cuanto pasa de `max`. None si pasa.
pub fn distancia(a: &str, b: &str, max: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let ancho = b.len() + 1;
    let mut filas = vec![vec![0usize; ancho]; a.len() + 1];
    for (j, celda) in filas[0].iter_mut().enumerate() {
        *celda = j;
    }
    for i in 1..=a.len() {
        filas[i][0] = i;
        let mut minimo = filas[i][0];
        for j in 1..=b.len() {
            let coste = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (filas[i - 1][j] + 1)
                .min(filas[i][j - 1] + 1)
                .min(filas[i - 1][j - 1] + coste);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(filas[i - 2][j - 2] + 1);
            }
            filas[i][j] = d;
            minimo = minimo.min(d);
        }
        if minimo > max {
            return None;
        }
    }
    let d = filas[a.len()][b.len()];
    (d <= max).then_some(d)
}

/// La palabra del índice que corrige `escrita`, de entre `candidatas`
/// (término y en cuántas páginas sale). Gana la de menos errores; a igualdad,
/// la que sale en más páginas. None si `escrita` no admite corrección.
pub fn corregir<'a>(
    escrita: &str,
    candidatas: impl IntoIterator<Item = (&'a str, u64)>,
) -> Option<String> {
    if !es_palabra(escrita) {
        return None;
    }
    let max = errores_admitidos(escrita.chars().count());
    if max == 0 {
        return None;
    }
    let mut mejor: Option<(usize, u64, &str)> = None;
    for (termino, paginas) in candidatas {
        if termino == escrita || !es_palabra(termino) {
            continue;
        }
        let Some(d) = distancia(escrita, termino, max) else {
            continue;
        };
        let gana = match mejor {
            None => true,
            Some((md, mp, mt)) => {
                (d, std::cmp::Reverse(paginas), termino) < (md, std::cmp::Reverse(mp), mt)
            }
        };
        if gana {
            mejor = Some((d, paginas, termino));
        }
    }
    mejor.map(|(_, _, t)| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distancias() {
        assert_eq!(distancia("bomba", "bomba", 1), Some(0));
        assert_eq!(distancia("bonba", "bomba", 1), Some(1));
        assert_eq!(distancia("boma", "bomba", 1), Some(1));
        assert_eq!(distancia("bommba", "bomba", 1), Some(1));
        assert_eq!(distancia("bmoba", "bomba", 1), Some(1)); // trasposición
        assert_eq!(distancia("bnoba", "bomba", 1), None);
        assert_eq!(distancia("electrovalbla", "electrovalvula", 2), Some(2));
        assert_eq!(distancia("abc", "abcdef", 2), None);
    }

    #[test]
    fn solo_palabras_largas_de_letras() {
        let indice = [
            ("cilindro", 3),
            ("contactor", 9),
            ("contacto", 1),
            ("km3", 5),
        ];
        let c = |e| corregir(e, indice.iter().map(|&(t, n)| (t, n)));
        assert_eq!(c("cilimdro").as_deref(), Some("cilindro"));
        assert_eq!(c("contactro").as_deref(), Some("contactor"));
        // A igualdad de errores, la que sale en más páginas
        assert_eq!(c("contactos").as_deref(), Some("contactor"));
        // Cortas, referencias o demasiados errores: nada
        assert_eq!(c("kn3"), None);
        assert_eq!(c("cilo"), None);
        assert_eq!(c("cilxxxro"), None);
        // 8 letras admiten 2 errores; 7, solo 1
        assert_eq!(c("cxlxndro").as_deref(), Some("cilindro"));
        assert_eq!(c("cxlxndr"), None);
    }
}
