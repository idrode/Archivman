//! Referencias cruzadas entre hojas de un esquema.
//!
//! Una marca `/4.2` o `//127.05` dice «esto sigue en la hoja 127, columna 5».
//! La hoja es el número del cajetín (`Page 127`), que no tiene por qué ser la
//! página del PDF (delante suele haber portada e índices).
//!
//! Cada marca se asigna a la referencia de la que habla, por su posición:
//! 1. la palabra que tiene justo a la izquierda en la misma línea, si es una
//!    referencia (`I:5.2- //127.05`);
//! 2. si no, la referencia que tiene encima (`-KM1` con `/4.2` debajo, o la
//!    tabla de contactos bajo la bobina: `13-14 NA /4.2`).
//!
//! Las posiciones salen de `pdftotext -bbox` o, en páginas escaneadas, de las
//! cajas de las palabras del OCR.

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::ocr;
use crate::tokens::normalizar;

/// Palabra y su caja en puntos, con el origen arriba a la izquierda.
#[derive(Debug, Clone, PartialEq)]
pub struct Caja {
    pub t: String,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Caja {
    fn alto(&self) -> f32 {
        (self.y1 - self.y0).max(1.0)
    }

    /// ¿Comparten al menos media línea en vertical?
    fn misma_linea(&self, otra: &Caja) -> bool {
        let solape = self.y1.min(otra.y1) - self.y0.max(otra.y0);
        solape >= 0.5 * self.alto().min(otra.alto())
    }

    /// ¿Se tocan en vertical? Para la marca pegada a su referencia, que a
    /// veces va en letra más pequeña y más alta (`24V-S` con `/3.3`).
    fn se_tocan_en_vertical(&self, otra: &Caja) -> bool {
        self.y1.min(otra.y1) > self.y0.max(otra.y0)
    }

    /// Distancia en horizontal entre las dos cajas (0 si se solapan).
    fn distancia_x(&self, otra: &Caja) -> f32 {
        (otra.x0 - self.x1).max(self.x0 - otra.x1).max(0.0)
    }
}

/// Palabras de una página con su tamaño en puntos.
#[derive(Debug, Clone, Default)]
pub struct PaginaCajas {
    pub ancho: f32,
    pub alto: f32,
    pub palabras: Vec<Caja>,
}

impl PaginaCajas {
    /// Palabras del OCR (cajas en fracciones de la página) pasadas a puntos.
    pub fn desde_ocr(ancho: f32, alto: f32, palabras: &[ocr::Palabra]) -> Self {
        Self {
            ancho,
            alto,
            palabras: palabras
                .iter()
                .map(|p| Caja {
                    t: p.t.clone(),
                    x0: p.x * ancho,
                    y0: p.y * alto,
                    x1: (p.x + p.w) * ancho,
                    y1: (p.y + p.h) * alto,
                })
                .collect(),
        }
    }
}

/// Marca de referencia cruzada de una página.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marca {
    /// Referencia de la que habla (`I:5.2`, `-KM1`); vacía si no hay ninguna
    /// cerca (la marca sigue llevando a su hoja).
    pub referencia: String,
    pub hoja: u64,
    pub columna: u32,
    /// Página del PDF con esa hoja; None si no está en el PDF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destino: Option<u64>,
    /// Caja de la marca en fracciones de la página (origen arriba a la
    /// izquierda), para poder tocarla en el lector.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Cajas de cada página de un PDF (la página 1 es el elemento 0).
pub fn leer_pdf(pdf: &Path) -> Result<Vec<PaginaCajas>> {
    let salida = Command::new("pdftotext")
        .args(["-bbox", "-enc", "UTF-8", "-q"])
        .arg(pdf)
        .arg("-")
        .stdin(Stdio::null())
        .output()
        .context("no se pudo ejecutar `pdftotext -bbox`")?;
    if !salida.status.success() {
        bail!(
            "pdftotext -bbox falló ({}): {}",
            salida.status,
            String::from_utf8_lossy(&salida.stderr).trim()
        );
    }
    Ok(leer_bbox(&String::from_utf8_lossy(&salida.stdout)))
}

/// Lee la salida de `pdftotext -bbox`: una línea `<page ...>` por página y
/// una `<word ...>texto</word>` por palabra.
fn leer_bbox(html: &str) -> Vec<PaginaCajas> {
    let mut paginas = Vec::new();
    for linea in html.lines().map(str::trim) {
        if linea.starts_with("<page ") {
            paginas.push(PaginaCajas {
                ancho: atributo(linea, "width").unwrap_or(0.0),
                alto: atributo(linea, "height").unwrap_or(0.0),
                palabras: Vec::new(),
            });
        } else if let (Some(resto), Some(pagina)) =
            (linea.strip_prefix("<word "), paginas.last_mut())
        {
            let Some((cab, texto)) = resto.split_once('>') else {
                continue;
            };
            let texto = texto.trim_end_matches("</word>");
            let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                atributo(cab, "xMin"),
                atributo(cab, "yMin"),
                atributo(cab, "xMax"),
                atributo(cab, "yMax"),
            ) else {
                continue;
            };
            pagina.palabras.push(Caja {
                t: desescapar(texto),
                x0,
                y0,
                x1,
                y1,
            });
        }
    }
    paginas
}

fn atributo(etiqueta: &str, nombre: &str) -> Option<f32> {
    let inicio = etiqueta.find(&format!("{nombre}=\""))? + nombre.len() + 2;
    let fin = etiqueta[inicio..].find('"')? + inicio;
    etiqueta[inicio..fin].parse().ok()
}

fn desescapar(texto: &str) -> String {
    texto
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Hoja y columna de una marca (`/4.2`, `//127.05`), o None si no lo es.
pub fn leer_marca(palabra: &str) -> Option<(u64, u32)> {
    let p = palabra.trim_end_matches([',', ';', ')']);
    let p = p.strip_prefix("//").or_else(|| p.strip_prefix('/'))?;
    let (hoja, columna) = p.split_once('.')?;
    let cifras = |s: &str, max: usize| {
        !s.is_empty() && s.len() <= max && s.chars().all(|c| c.is_ascii_digit())
    };
    if !cifras(hoja, 6) || !cifras(columna, 2) {
        return None;
    }
    Some((hoja.parse().ok()?, columna.parse().ok()?))
}

/// La referencia tal como se enseña: sin signos al final (`I:5.2-` ->
/// `I:5.2`) ni al principio, salvo los prefijos de designación (`-KM1`).
pub fn limpiar_referencia(palabra: &str) -> &str {
    palabra
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .trim_start_matches(|c: char| !c.is_alphanumeric() && !"-=+%".contains(c))
}

/// ¿Es una referencia (letras y cifras: `-KM1`, `I:5.2`, `Y12`, `X1:15`)?
/// No lo son las palabras (`bomba`), los números (`13-14`) ni las marcas.
pub fn es_referencia(palabra: &str) -> bool {
    let r = limpiar_referencia(palabra);
    !r.is_empty()
        && r.chars().count() <= 40
        && !r.starts_with('/')
        && leer_marca(palabra).is_none()
        && r.chars().any(char::is_alphabetic)
        && r.chars().any(|c| c.is_ascii_digit())
}

/// Palabra con la marca pegada (`I:5.4-//13.08`): referencia y marca por
/// separado, con la caja repartida según las letras. Solo con `//`: con una
/// barra sería ambiguo (`I:13.1/11` es una dirección de PLC).
fn separar(c: &Caja) -> Option<(Caja, Caja)> {
    let corte = c.t.find("//").filter(|&i| i > 0)?;
    let (izq, der) = c.t.split_at(corte);
    if leer_marca(der).is_none() || !es_referencia(izq) {
        return None;
    }
    let total = c.t.chars().count() as f32;
    let x = c.x0 + (c.x1 - c.x0) * izq.chars().count() as f32 / total;
    Some((
        Caja {
            t: izq.to_string(),
            x1: x,
            ..c.clone()
        },
        Caja {
            t: der.to_string(),
            x0: x,
            ..c.clone()
        },
    ))
}

/// Cuánto se busca alrededor de una marca, en altos de su letra.
const HUECO_LINEA: f32 = 2.0;
const ENCIMA_MAX: f32 = 12.0;
const ENCIMA_LADO: f32 = 3.0;

/// Recorre hacia la izquierda el texto seguido de la línea de la marca.
/// Devuelve la primera referencia que encuentra (`I:5.2- //127.05`,
/// `-B5 Presostato /12.1`) o, si no hay, la caja de todo ese texto
/// (`Marcha bomba /5.1`), para buscar la referencia encima.
fn en_la_linea<'a>(palabras: &'a [Caja], m: &Caja) -> Result<&'a Caja, Caja> {
    let tope = HUECO_LINEA * m.alto();
    let mut actual = m.clone();
    while let Some(w) = palabras
        .iter()
        .filter(|w| leer_marca(&w.t).is_none() && w.se_tocan_en_vertical(m))
        .filter(|w| w.x1 <= actual.x0 + 1.0 && actual.x0 - w.x1 <= tope && w.x0 < actual.x0)
        .min_by(|a, b| (actual.x0 - a.x1).total_cmp(&(actual.x0 - b.x1)))
    {
        if es_referencia(&w.t) {
            return Ok(w);
        }
        actual.x0 = w.x0;
    }
    Err(actual)
}

/// ¿Lleva prefijo de designación de aparato (`-KM1`, `=A1+P2-KM1`, `+P2`)?
fn con_prefijo(palabra: &str) -> bool {
    limpiar_referencia(palabra).starts_with(['-', '=', '+'])
}

/// La referencia más cercana por encima de `linea`, en la misma columna;
/// con `prefijo`, solo las de aparato (`-KM1`): entre la bobina y su tabla
/// de contactos están sus bornes `A1` y `A2`, que también parecen referencias.
fn encima<'a>(palabras: &'a [Caja], m: &Caja, prefijo: bool) -> Option<&'a Caja> {
    let alto = m.alto();
    let candidatas: Vec<&Caja> = palabras
        .iter()
        .filter(|w| es_referencia(&w.t) && !w.misma_linea(m))
        .filter(|w| {
            let hueco = m.y0 - w.y1;
            hueco >= -1.0 && hueco <= ENCIMA_MAX * alto && w.distancia_x(m) <= ENCIMA_LADO * alto
        })
        .collect();
    candidatas
        .into_iter()
        .filter(|w| !prefijo || con_prefijo(&w.t))
        .min_by(|a, b| {
            (m.y0 - a.y1)
                .total_cmp(&(m.y0 - b.y1))
                .then(a.distancia_x(m).total_cmp(&b.distancia_x(m)))
        })
}

/// Referencia de la marca que tiene justo encima en la misma columna (la
/// tabla de contactos de una bobina sigue hacia abajo más allá de donde se
/// busca la bobina). `hechas`: marcas ya asignadas, con su referencia.
fn heredada(hechas: &[(&Caja, String)], m: &Caja) -> Option<String> {
    let alto = m.alto();
    hechas
        .iter()
        .filter(|(o, r)| {
            let hueco = m.y0 - o.y1;
            !r.is_empty() && (o.x0 - m.x0).abs() <= alto && hueco >= -1.0 && hueco <= 3.0 * alto
        })
        .min_by(|(a, _), (b, _)| (m.y0 - a.y1).total_cmp(&(m.y0 - b.y1)))
        .map(|(_, r)| r.clone())
}

/// En una tabla (lista de bornes, de componentes) con columna de hoja: la
/// marca está en una columna de marcas alineadas y su referencia es la
/// primera de la fila, a partir de la marca anterior de la misma fila (dos
/// tablas lado a lado no se mezclan).
fn en_la_fila<'a>(palabras: &'a [Caja], marcas: &[&Caja], m: &Caja) -> Option<&'a Caja> {
    let alto = m.alto();
    let alineadas = marcas
        .iter()
        .filter(|o| (o.x0 - m.x0).abs() <= alto && !o.misma_linea(m))
        .count();
    if alineadas < 2 {
        return None;
    }
    let desde = marcas
        .iter()
        .filter(|o| o.misma_linea(m) && o.x1 <= m.x0)
        .map(|o| o.x1)
        .fold(f32::MIN, f32::max);
    palabras
        .iter()
        .filter(|w| w.misma_linea(m) && w.x0 >= desde && w.x1 <= m.x0 + 1.0)
        .filter(|w| es_referencia(&w.t))
        .min_by(|a, b| a.x0.total_cmp(&b.x0))
}

/// Marcas de una página, con su referencia (sin destino: eso depende del
/// resto del PDF), de arriba abajo y de izquierda a derecha.
pub fn marcas(pagina: &PaginaCajas) -> Vec<Marca> {
    let mut palabras = Vec::with_capacity(pagina.palabras.len());
    for c in &pagina.palabras {
        match separar(c) {
            Some((r, m)) => palabras.extend([r, m]),
            None => palabras.push(c.clone()),
        }
    }
    let mut todas: Vec<&Caja> = palabras
        .iter()
        .filter(|w| leer_marca(&w.t).is_some())
        .collect();
    // De arriba abajo: la herencia necesita las de encima ya asignadas
    todas.sort_by(|a, b| a.y0.total_cmp(&b.y0).then(a.x0.total_cmp(&b.x0)));
    let mut hechas: Vec<(&Caja, String)> = Vec::with_capacity(todas.len());
    for &m in &todas {
        let limpia = |w: &Caja| limpiar_referencia(&w.t).to_string();
        let referencia = match en_la_linea(&palabras, m) {
            Ok(w) => Some(limpia(w)),
            Err(linea) => encima(&palabras, &linea, true)
                .or_else(|| en_la_fila(&palabras, &todas, m))
                .map(limpia)
                .or_else(|| heredada(&hechas, m))
                .or_else(|| encima(&palabras, &linea, false).map(limpia)),
        }
        .unwrap_or_default();
        if referencia.is_empty() {
            tracing::debug!("marca {} sin referencia en ({:.0}, {:.0})", m.t, m.x0, m.y0);
        }
        hechas.push((m, referencia));
    }
    let (ancho, alto) = (pagina.ancho.max(1.0), pagina.alto.max(1.0));
    hechas
        .into_iter()
        .filter_map(|(m, referencia)| {
            let (hoja, columna) = leer_marca(&m.t)?;
            Some(Marca {
                referencia,
                hoja,
                columna,
                destino: None,
                x: m.x0 / ancho,
                y: m.y0 / alto,
                w: (m.x1 - m.x0) / ancho,
                h: (m.y1 - m.y0) / alto,
            })
        })
        .collect()
}

/// Número de hoja escrito junto a una etiqueta (`127`, `127/310`, `/127`).
fn leer_numero(palabra: &str) -> Option<u64> {
    let p = palabra.trim_start_matches('/');
    let n = p.split('/').next()?;
    if n.is_empty() || n.len() > 6 || !n.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// Número de hoja del cajetín: una de las `etiquetas` (ya normalizadas) en
/// la esquina de abajo a la derecha, con el número al lado o justo debajo.
pub fn numero_hoja(pagina: &PaginaCajas, etiquetas: &[String]) -> Option<u64> {
    let ps = &pagina.palabras;
    ps.iter()
        .filter(|w| {
            w.x0 >= 0.5 * pagina.ancho
                && w.y0 >= 0.6 * pagina.alto
                && etiquetas.contains(&normalizar(w.t.trim_end_matches(':')))
        })
        .find_map(|e| {
            let alto = e.alto();
            // Al lado: la primera palabra a la derecha que no sea «:»
            let al_lado = ps
                .iter()
                .filter(|w| w.misma_linea(e) && w.x0 >= e.x1 - 1.0 && w.x0 - e.x1 <= 8.0 * alto)
                .filter(|w| !w.t.trim_matches(':').is_empty())
                .min_by(|a, b| a.x0.total_cmp(&b.x0))
                .and_then(|w| leer_numero(&w.t));
            // Debajo: la palabra más cercana que quede debajo
            let debajo = || {
                ps.iter()
                    // El valor suele ir en su casilla, más grande y centrado:
                    // algo a la derecha de la etiqueta
                    .filter(|w| {
                        let hueco = w.y0 - e.y1;
                        hueco >= -1.0 && hueco <= 3.0 * alto && e.distancia_x(w) <= 10.0 * alto
                    })
                    .filter(|w| !w.misma_linea(e))
                    .min_by(|a, b| {
                        (a.y0 - e.y1)
                            .total_cmp(&(b.y0 - e.y1))
                            .then(a.x0.total_cmp(&b.x0))
                    })
                    .and_then(|w| leer_numero(&w.t))
            };
            al_lado.or_else(debajo)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caja(t: &str, x0: f32, y0: f32) -> Caja {
        // Letra de 8 puntos de alto y 5 de ancho, como Helvetica a 9
        Caja {
            t: t.to_string(),
            x0,
            y0,
            x1: x0 + 5.0 * t.chars().count() as f32,
            y1: y0 + 8.0,
        }
    }

    fn pagina(palabras: Vec<Caja>) -> PaginaCajas {
        PaginaCajas {
            ancho: 1191.0,
            alto: 842.0,
            palabras,
        }
    }

    fn refs(p: &PaginaCajas) -> Vec<(String, u64, u32)> {
        marcas(p)
            .into_iter()
            .map(|m| (m.referencia, m.hoja, m.columna))
            .collect()
    }

    #[test]
    fn lee_marcas() {
        assert_eq!(leer_marca("/4.2"), Some((4, 2)));
        assert_eq!(leer_marca("//127.05"), Some((127, 5)));
        assert_eq!(leer_marca("/12.3,"), Some((12, 3)));
        for no in [
            "4.2",
            "/4",
            "/4.",
            "/a.2",
            "/4.123",
            "///4.2",
            "I:13.1/11",
            "1/2",
        ] {
            assert_eq!(leer_marca(no), None, "{no}");
        }
    }

    #[test]
    fn que_es_referencia() {
        for si in [
            "-KM1",
            "I:5.2-",
            "Y12",
            "X1:15",
            "=A1+P2-KM3",
            "24V-S",
            "%Q1.0",
        ] {
            assert!(es_referencia(si), "{si}");
        }
        for no in [
            "bomba", "NA", "13-14", "1-2", "//127.05", "/4.2", "127", "-", ":",
        ] {
            assert!(!es_referencia(no), "{no}");
        }
        assert_eq!(limpiar_referencia("I:5.2-"), "I:5.2");
        assert_eq!(limpiar_referencia("-KM1"), "-KM1");
        assert_eq!(limpiar_referencia("(Y12),"), "Y12");
    }

    #[test]
    fn marca_en_la_misma_linea() {
        let p = pagina(vec![
            caja("I:5.2-", 150.0, 200.0),
            caja("//127.05", 183.0, 200.0),
            caja("I:5.3-", 150.0, 230.0),
            caja("//127.07", 183.0, 230.0),
        ]);
        assert_eq!(
            refs(&p),
            [("I:5.2".into(), 127, 5), ("I:5.3".into(), 127, 7)]
        );
    }

    #[test]
    fn marca_pegada() {
        let p = pagina(vec![caja("I:5.4-//13.08", 150.0, 260.0)]);
        let m = marcas(&p);
        assert_eq!(m.len(), 1);
        assert_eq!(
            (m[0].referencia.as_str(), m[0].hoja, m[0].columna),
            ("I:5.4", 13, 8)
        );
        // La caja es solo la de la marca, a la derecha
        assert!(m[0].x > 150.0 / 1191.0 + 0.01);
        // Una sola barra no se separa: es una dirección de PLC
        assert!(marcas(&pagina(vec![caja("I:13.1/11", 0.0, 0.0)])).is_empty());
    }

    #[test]
    fn marca_debajo_y_tabla_de_contactos() {
        let p = pagina(vec![
            caja("-KM1", 400.0, 194.0),
            caja("Contactor", 400.0, 206.0),
            // Bornes de la bobina, entre ella y la tabla: no cuentan
            caja("A1", 400.0, 220.0),
            caja("A2", 400.0, 240.0),
            caja("1-2", 395.0, 254.0),
            caja("NA", 415.0, 254.0),
            caja("/10.2", 435.0, 254.0),
            caja("13-14", 395.0, 290.0),
            caja("NA", 425.0, 290.0),
            caja("/13.3", 440.0, 290.0),
            // Filas que ya quedan lejos de la bobina: siguen siendo suyas
            caja("23-24", 395.0, 302.0),
            caja("/13.4", 440.0, 302.0),
            caja("31-32", 395.0, 314.0),
            caja("/13.5", 440.0, 314.0),
            caja("41-42", 395.0, 326.0),
            caja("/13.6", 440.0, 326.0),
            // Otra bobina lejos, a la derecha: no se mezcla
            caja("-KA1", 700.0, 194.0),
            caja("/14.1", 700.0, 206.0),
        ]);
        assert_eq!(
            refs(&p),
            [
                ("-KA1".into(), 14, 1),
                ("-KM1".into(), 10, 2),
                ("-KM1".into(), 13, 3),
                ("-KM1".into(), 13, 4),
                ("-KM1".into(), 13, 5),
                ("-KM1".into(), 13, 6),
            ]
        );
    }

    #[test]
    fn palabra_a_la_izquierda_que_no_es_referencia() {
        // «Marcha bomba /5.1» bajo el pulsador: es del pulsador
        let p = pagina(vec![
            caja("-S2", 100.0, 100.0),
            caja("Marcha", 100.0, 112.0),
            caja("bomba", 135.0, 112.0),
            caja("/5.1", 163.0, 112.0),
        ]);
        assert_eq!(refs(&p), [("-S2".into(), 5, 1)]);
        // Con la referencia al principio de la misma línea
        let p = pagina(vec![
            caja("-B5", 100.0, 100.0),
            caja("Presostato", 120.0, 100.0),
            caja("/12.1", 173.0, 100.0),
        ]);
        assert_eq!(refs(&p), [("-B5".into(), 12, 1)]);
    }

    #[test]
    fn tablas_con_columna_de_hoja() {
        // Dos tablas lado a lado: bornes (borne, interior, exterior, hoja) y
        // componentes (ref., descripción, datos, hoja)
        let mut p = Vec::new();
        for (i, (borne, int, ext, hoja)) in [
            ("X1:1", "-F2:2", "-M1:U1", "/2.2"),
            ("X1:2", "-F2:4", "-M1:V1", "/2.3"),
            ("X1:3", "-F2:6", "-M1:W1", "/2.3"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 100.0 + 16.0 * i as f32;
            p.extend([
                caja(borne, 50.0, y),
                caja(int, 120.0, y),
                caja(ext, 190.0, y),
                caja(hoja, 330.0, y),
            ]);
        }
        for (i, (r, datos, hoja)) in [
            ("-Z0", "HLP", "/1.2"),
            ("-P1", "cm3/rev", "/1.2"),
            ("-M1", "kW", "/1.1"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 100.0 + 16.0 * i as f32;
            p.extend([
                caja(r, 400.0, y),
                caja(datos, 480.0, y),
                caja(hoja, 548.0, y),
            ]);
        }
        let r = refs(&pagina(p));
        let r: Vec<&str> = r.iter().map(|(r, _, _)| r.as_str()).collect();
        assert_eq!(r, ["X1:1", "-Z0", "X1:2", "-P1", "X1:3", "-M1"]);
    }

    #[test]
    fn marca_sin_referencia() {
        let p = pagina(vec![
            caja("-KM1", 100.0, 100.0),
            caja("//11.05", 900.0, 400.0),
        ]);
        assert_eq!(refs(&p), [(String::new(), 11, 5)]);
    }

    #[test]
    fn marca_pequena_y_mas_alta() {
        let p = pagina(vec![
            Caja {
                t: "24V-S".into(),
                x0: 46.7,
                y0: 81.8,
                x1: 68.0,
                y1: 88.9,
            },
            Caja {
                t: "/3.3".into(),
                x0: 73.7,
                y0: 77.2,
                x1: 83.9,
                y1: 82.9,
            },
        ]);
        assert_eq!(refs(&p), [("24V-S".into(), 3, 3)]);
    }

    #[test]
    fn numero_de_hoja() {
        let etiquetas = ["page".to_string(), "hoja".to_string()];
        // Debajo de «Page»; «Page Denomination» no confunde
        let p = pagina(vec![
            caja("Page", 700.0, 784.0),
            caja("Denomination", 724.0, 784.0),
            caja(":", 700.0, 799.0),
            caja("Mando", 705.0, 799.0),
            caja("Page", 1080.0, 784.0),
            caja("12", 1080.0, 799.0),
        ]);
        assert_eq!(numero_hoja(&p, &etiquetas), Some(12));
        // Al lado, con dos puntos y con el total
        let p = pagina(vec![
            caja("Hoja:", 1000.0, 784.0),
            caja("127/310", 1030.0, 784.0),
        ]);
        assert_eq!(numero_hoja(&p, &etiquetas), Some(127));
        let p = pagina(vec![
            caja("Page", 1000.0, 784.0),
            caja(":", 1022.0, 784.0),
            caja("13", 1028.0, 784.0),
        ]);
        assert_eq!(numero_hoja(&p, &etiquetas), Some(13));
        // Arriba a la izquierda no es el cajetín
        let p = pagina(vec![caja("Page", 100.0, 100.0), caja("5", 125.0, 100.0)]);
        assert_eq!(numero_hoja(&p, &etiquetas), None);
    }

    #[test]
    fn marcas_en_paginas_escaneadas() {
        // Cajas del OCR en fracciones de la página: las mismas reglas
        let palabra = |t: &str, x: f32, y: f32, w: f32| ocr::Palabra {
            t: t.into(),
            x,
            y,
            w,
            h: 0.01,
        };
        let p = PaginaCajas::desde_ocr(
            1191.0,
            842.0,
            &[
                palabra("I:5.2-", 0.10, 0.20, 0.02),
                palabra("//127.05", 0.125, 0.20, 0.03),
            ],
        );
        assert_eq!(p.palabras[1].x0, 0.125 * 1191.0);
        let m = marcas(&p);
        assert_eq!(refs(&p), [("I:5.2".into(), 127, 5)]);
        assert!((m[0].x - 0.125).abs() < 1e-6 && (m[0].w - 0.03).abs() < 1e-6);
    }

    #[test]
    fn lee_la_salida_de_pdftotext() {
        let html = r#"<doc>
  <page width="1191.000000" height="842.000000">
    <word xMin="150.000000" yMin="193.538000" xMax="170.511000" yMax="201.863000">I:5.2-</word>
    <word xMin="173.013000" yMin="193.538000" xMax="200.535000" yMax="201.863000">//13.05</word>
  </page>
  <page width="595.000000" height="842.000000">
    <word xMin="1" yMin="2" xMax="3" yMax="4">A&amp;B</word>
  </page>
</doc>"#;
        let p = leer_bbox(html);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].palabras[1].t, "//13.05");
        assert_eq!(p[1].palabras[0].t, "A&B");
        assert_eq!(p[1].ancho, 595.0);
        assert_eq!(refs(&p[0]), [("I:5.2".into(), 13, 5)]);
    }
}
