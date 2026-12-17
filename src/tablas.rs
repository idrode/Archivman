//! Hojas de cálculo (Excel y LibreOffice): sus hojas, sus filas y la cabecera
//! de cada columna. Se leen con `calamine`, sin programas externos; de las
//! fórmulas, el último valor que se guardó.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use calamine::{Data, Dimensions, ExcelDateTime, Reader, SheetType, Sheets, open_workbook_auto};

/// Extensiones que se leen (sin distinguir mayúsculas).
pub const EXTENSIONES: [&str; 5] = ["xlsx", "xlsm", "xlsb", "xls", "ods"];

/// Filas del principio de cada bloque en las que se busca la cabecera: encima
/// puede haber un título, la máquina, la fecha...
const MAX_HASTA_CABECERA: usize = 10;

/// ¿Es una hoja de cálculo, por su extensión?
pub fn es_tabla(archivo: &str) -> bool {
    Path::new(archivo)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONES.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Fila con algo escrito.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fila {
    /// Número de fila, el que se ve en Excel.
    pub n: u64,
    /// Texto de cada celda, desde la primera columna usada de la hoja; las
    /// vacías del final no están.
    pub celdas: Vec<String>,
    /// Es la cabecera de una tabla (`Referencia | Descripción`).
    pub cabecera: bool,
    /// Posición en `Hoja::filas` de la cabecera que le toca.
    de: Option<usize>,
}

/// Hoja con sus filas, sin las vacías.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hoja {
    pub nombre: String,
    pub filas: Vec<Fila>,
}

impl Hoja {
    fn nueva(nombre: String, filas: Vec<(u64, Vec<String>)>) -> Self {
        let mut hoja = Self {
            nombre,
            filas: filas
                .into_iter()
                .map(|(n, celdas)| Fila {
                    n,
                    celdas,
                    cabecera: false,
                    de: None,
                })
                .collect(),
        };
        hoja.poner_cabeceras();
        hoja
    }

    /// Busca la cabecera de cada bloque (filas seguidas, sin ninguna vacía en
    /// medio). Un bloque sin cabecera sigue con la del anterior: las tablas
    /// largas suelen tener filas vacías para separar.
    fn poner_cabeceras(&mut self) {
        let mut actual = None;
        let mut desde = 0;
        while desde < self.filas.len() {
            let mut hasta = desde + 1;
            while hasta < self.filas.len() && self.filas[hasta].n == self.filas[hasta - 1].n + 1 {
                hasta += 1;
            }
            let propia = buscar_cabecera(&self.filas[desde..hasta]).map(|i| desde + i);
            for i in desde..hasta {
                let repetida = propia.is_some_and(|p| self.filas[i].celdas == self.filas[p].celdas);
                if repetida {
                    actual = propia;
                    self.filas[i].cabecera = true;
                } else if propia.is_none_or(|p| i > p) {
                    self.filas[i].de = actual;
                }
            }
            desde = hasta;
        }
    }

    /// Celdas con algo escrito y la cabecera de su columna (vacía si no
    /// tiene). Una fila con una sola celda es un título o un apartado: no es
    /// un dato de la primera columna, así que va sin cabecera.
    pub fn celdas_con_cabecera<'a>(&'a self, fila: &'a Fila) -> Vec<(&'a str, &'a str)> {
        let cabecera = fila
            .de
            .filter(|_| escritas(&fila.celdas).nth(1).is_some())
            .map(|i| self.filas[i].celdas.as_slice())
            .unwrap_or_default();
        fila.celdas
            .iter()
            .enumerate()
            .filter(|(_, v)| !v.is_empty())
            .map(|(i, v)| (cabecera.get(i).map_or("", String::as_str), v.as_str()))
            .collect()
    }
}

fn escritas(celdas: &[String]) -> impl Iterator<Item = &String> {
    celdas.iter().filter(|c| !c.is_empty())
}

fn con_cifras(texto: &str) -> bool {
    texto.chars().any(|c| c.is_ascii_digit())
}

/// Cabecera de una tabla: varias celdas sin ninguna cifra y, debajo de alguna,
/// una columna donde casi todo lleva cifras (referencias, planos, cantidades).
/// Si no está claro, ninguna: una fila de datos tomada por cabecera no se
/// encontraría.
fn buscar_cabecera(bloque: &[Fila]) -> Option<usize> {
    (0..bloque.len().min(MAX_HASTA_CABECERA)).find(|&i| {
        let celdas = &bloque[i].celdas;
        escritas(celdas).nth(1).is_some()
            && !escritas(celdas).any(|c| con_cifras(c))
            && celdas.iter().enumerate().any(|(col, titulo)| {
                let columna: Vec<&String> = bloque[i + 1..]
                    .iter()
                    .filter(|f| escritas(&f.celdas).nth(1).is_some())
                    .filter_map(|f| f.celdas.get(col))
                    .filter(|c| !c.is_empty())
                    .collect();
                let cifras = columna.iter().filter(|c| con_cifras(c)).count();
                !titulo.is_empty() && cifras * 2 > columna.len()
            })
    })
}

/// Lee todas las hojas con celdas de un libro, también las ocultas.
pub fn leer(ruta: &Path) -> Result<Vec<Hoja>> {
    let mut libro = open_workbook_auto(ruta).context("no se pudo abrir la hoja de cálculo")?;
    let nombres: Vec<String> = libro
        .sheets_metadata()
        .iter()
        .filter(|h| h.typ == SheetType::WorkSheet)
        .map(|h| h.name.clone())
        .collect();
    let mut hojas = Vec::with_capacity(nombres.len());
    for nombre in nombres {
        let rango = libro
            .worksheet_range(&nombre)
            .with_context(|| format!("no se pudo leer la hoja «{nombre}»"))?;
        let Some((fila0, col0)) = rango.start() else {
            hojas.push(Hoja::nueva(nombre, Vec::new()));
            continue;
        };
        let mut filas: Vec<Vec<String>> = rango
            .rows()
            .map(|f| f.iter().map(texto_celda).collect())
            .collect();
        for d in combinadas(&mut libro, &nombre) {
            repetir_combinada(&mut filas, (fila0, col0), d);
        }
        let filas = filas
            .into_iter()
            .enumerate()
            .filter_map(|(i, mut celdas)| {
                let usadas = celdas.iter().rposition(|c| !c.is_empty())? + 1;
                celdas.truncate(usadas);
                Some((u64::from(fila0) + i as u64 + 1, celdas))
            })
            .collect();
        hojas.push(Hoja::nueva(nombre, filas));
    }
    Ok(hojas)
}

/// Celdas combinadas de una hoja. Si no se pueden leer (o el formato no las
/// da), ninguna: solo falta el valor repetido en las filas de abajo.
fn combinadas<RS: std::io::Read + std::io::Seek>(
    libro: &mut Sheets<RS>,
    nombre: &str,
) -> Vec<Dimensions> {
    match libro {
        Sheets::Xlsx(l) => l.merge_cells_by_sheet_name(nombre).unwrap_or_default(),
        Sheets::Xls(l) => l.merge_cells_by_sheet_name(nombre).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Una celda combinada hacia abajo (`Grupo hidráulico` al lado de sus cinco
/// válvulas) vale para todas sus filas; Excel solo la guarda en la primera.
fn repetir_combinada(filas: &mut [Vec<String>], (fila0, col0): (u32, u32), d: Dimensions) {
    if d.start.1 != d.end.1 || d.start.0 < fila0 || d.start.1 < col0 {
        return;
    }
    let (primera, col) = ((d.start.0 - fila0) as usize, (d.start.1 - col0) as usize);
    let Some(valor) = filas.get(primera).and_then(|f| f.get(col)).cloned() else {
        return;
    };
    let ultima = ((d.end.0 - fila0) as usize).min(filas.len() - 1);
    for fila in &mut filas[primera..=ultima] {
        if let Some(celda) = fila.get_mut(col) {
            celda.clone_from(&valor);
        }
    }
}

/// Texto de una celda, en una línea: `15` y no `15.0`, las fechas como
/// `03/02/2025`.
fn texto_celda(celda: &Data) -> String {
    match celda {
        Data::Empty => String::new(),
        Data::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        Data::Int(n) => n.to_string(),
        Data::Float(n) => numero(*n),
        Data::Bool(b) => if *b { "VERDADERO" } else { "FALSO" }.to_string(),
        Data::DateTime(f) => fecha(f),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(e) => e.to_string(),
    }
}

/// Sin los decimales de más que deja el cálculo (0,1 + 0,2).
fn numero(n: f64) -> String {
    let redondo = (n * 1e9).round() / 1e9;
    if redondo != 0.0 && redondo.is_finite() {
        redondo.to_string()
    } else {
        n.to_string()
    }
}

fn fecha(f: &ExcelDateTime) -> String {
    let dias = f.as_f64();
    if f.is_duration() {
        let minutos = (dias * 1440.0).round() as i64;
        return format!("{}:{:02}", minutos / 60, (minutos % 60).abs());
    }
    let (a, m, d, h, min, ..) = f.to_ymd_hms_milli();
    if (0.0..1.0).contains(&dias) {
        format!("{h:02}:{min:02}")
    } else if dias.fract() == 0.0 {
        format!("{d:02}/{m:02}/{a}")
    } else {
        format!("{d:02}/{m:02}/{a} {h:02}:{min:02}")
    }
}

/// Columnas de cada fila que hay que marcar. `escritos`: lo que se buscó;
/// `otros`: lo que se encontró en su lugar (sinónimos, erratas, trozos);
/// `contexto`: lo que ya dicen la máquina y las carpetas. Solo las filas con
/// todo lo buscado; si no hay ninguna (la máquina se buscó por un alias), las
/// que tengan algo.
pub fn marcas(
    hoja: &Hoja,
    escritos: &BTreeSet<String>,
    otros: &BTreeSet<String>,
    contexto: &BTreeSet<String>,
) -> Vec<Vec<usize>> {
    let terminos = |t: &str| -> BTreeSet<String> {
        crate::tokens::tokens_indice(t)
            .into_iter()
            .map(|t| t.text)
            .collect()
    };
    let de_la_hoja = terminos(&hoja.nombre);
    let mut completas = Vec::with_capacity(hoja.filas.len());
    let mut columnas: Vec<Vec<usize>> = Vec::with_capacity(hoja.filas.len());
    for fila in &hoja.filas {
        if fila.cabecera {
            columnas.push(Vec::new());
            completas.push(false);
            continue;
        }
        let celdas: Vec<BTreeSet<String>> = fila.celdas.iter().map(|c| terminos(c)).collect();
        let hay_otro = celdas.iter().any(|c| !c.is_disjoint(otros));
        let cabeceras: BTreeSet<String> = hoja
            .celdas_con_cabecera(fila)
            .into_iter()
            .flat_map(|(c, _)| terminos(c))
            .collect();
        completas.push(escritos.iter().all(|t| {
            hay_otro
                || contexto.contains(t)
                || de_la_hoja.contains(t)
                || cabeceras.contains(t)
                || celdas.iter().any(|c| c.contains(t))
        }));
        columnas.push(
            celdas
                .iter()
                .enumerate()
                .filter(|(_, c)| !c.is_disjoint(escritos) || !c.is_disjoint(otros))
                .map(|(i, _)| i)
                .collect(),
        );
    }
    if columnas
        .iter()
        .zip(&completas)
        .any(|(c, ok)| *ok && !c.is_empty())
    {
        for (c, ok) in columnas.iter_mut().zip(&completas) {
            if !ok {
                c.clear();
            }
        }
    }
    columnas
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hoja(filas: &[(u64, &[&str])]) -> Hoja {
        Hoja::nueva(
            "Hoja1".into(),
            filas
                .iter()
                .map(|(n, c)| (*n, c.iter().map(|c| c.to_string()).collect()))
                .collect(),
        )
    }

    fn cabeceras(h: &Hoja) -> Vec<u64> {
        h.filas.iter().filter(|f| f.cabecera).map(|f| f.n).collect()
    }

    #[test]
    fn extensiones() {
        for si in ["a.xlsx", "x/B.XLS", "c.ods", "d.xlsm", "e.xlsb"] {
            assert!(es_tabla(si), "{si}");
        }
        for no in ["a.pdf", "xlsx", "a.xlsx.txt", "ficha.md"] {
            assert!(!es_tabla(no), "{no}");
        }
    }

    #[test]
    fn cabecera_debajo_de_un_titulo() {
        let h = hoja(&[
            (1, &["LEYENDA PRENSA"]),
            (2, &["Referencia", "Descripción"]),
            (3, &["Y12", "Válvula de subida"]),
            (4, &["ELECTROVÁLVULAS"]),
            (5, &["Y13", "Válvula de bajada"]),
        ]);
        assert_eq!(cabeceras(&h), [2]);
        assert_eq!(
            h.celdas_con_cabecera(&h.filas[2]),
            [("Referencia", "Y12"), ("Descripción", "Válvula de subida")]
        );
        // Un apartado no es una referencia
        assert_eq!(
            h.celdas_con_cabecera(&h.filas[3]),
            [("", "ELECTROVÁLVULAS")]
        );
    }

    #[test]
    fn sin_cabecera_todo_son_datos() {
        let h = hoja(&[(1, &["Y12", "Subida"]), (2, &["Y13", "Bajada"])]);
        assert!(cabeceras(&h).is_empty());
        // Solo palabras: no se sabe, así que tampoco
        let h = hoja(&[(1, &["Rojo", "Fase"]), (2, &["Azul", "Neutro"])]);
        assert!(cabeceras(&h).is_empty());
    }

    #[test]
    fn cada_bloque_con_su_cabecera_o_la_anterior() {
        let h = hoja(&[
            (1, &["Ref", "Qué es"]),
            (2, &["Y1", "Subida"]),
            (4, &["Y2", "Bajada"]),
            (6, &["Motor", "Potencia"]),
            (7, &["M1", "5 kW"]),
        ]);
        assert_eq!(cabeceras(&h), [1, 6]);
        assert_eq!(h.celdas_con_cabecera(&h.filas[2])[0], ("Ref", "Y2"));
        assert_eq!(h.celdas_con_cabecera(&h.filas[4])[0], ("Motor", "M1"));
    }

    #[test]
    fn numeros_como_se_leen() {
        for (n, t) in [(15.0, "15"), (0.1 + 0.2, "0.3"), (-2.5, "-2.5"), (0.0, "0")] {
            assert_eq!(numero(n), t);
        }
    }

    #[test]
    fn se_marcan_las_filas_con_todo_lo_buscado() {
        let h = hoja(&[
            (1, &["Ref", "Qué es"]),
            (2, &["Y1", "Válvula de subida"]),
            (3, &["Y2", "Válvula de bajada"]),
        ]);
        let c = |t: &[&str]| t.iter().map(|t| t.to_string()).collect::<BTreeSet<_>>();
        let nada = c(&[]);
        let vacio: Vec<usize> = vec![];
        assert_eq!(
            marcas(&h, &c(&["valvula", "subida"]), &nada, &nada),
            [vacio.clone(), vec![1], vacio.clone()]
        );
        // La máquina no está en la fila, pero se sabe
        assert_eq!(
            marcas(&h, &c(&["prensa", "y2"]), &nada, &c(&["prensa"])),
            [vacio.clone(), vacio.clone(), vec![0]]
        );
        // Un alias que no se conoce no quita las marcas
        assert_eq!(
            marcas(&h, &c(&["p15", "y2"]), &nada, &nada),
            [vacio.clone(), vacio, vec![0]]
        );
    }
}
