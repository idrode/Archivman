//! OCR de las páginas escaneadas (sin texto) con `pdftoppm` y `tesseract`.
//!
//! - Solo se usa en páginas sin texto; los PDFs nunca se modifican.
//! - Cada página se lee dos veces: tal cual y girada 90° (los esquemas
//!   llevan muchas etiquetas en vertical).
//! - De cada palabra se guarda también dónde está en la hoja, para poder
//!   marcarla en el lector.
//! - Todo se guarda en una caché (por defecto `~/.cache/archivman/ocr`): solo
//!   la primera vez es lento. La caché se puede borrar cuando se quiera.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::tokens;

/// Cambia si cambia cómo se hace el OCR o lo que se guarda: invalida la caché.
/// 2: se guardan también las cajas de las palabras.
const VERSION: u32 = 2;
/// Resolución a la que se pasa la página a imagen.
const PPP: u32 = 300;
/// Idioma de tesseract, el primero que esté instalado. Uno solo: con varios
/// a la vez tarda el doble y en los esquemas (códigos y abreviaturas) lee
/// peor. Los acentos no hacen falta: la búsqueda no los distingue.
const IDIOMAS: [&str; 4] = ["eng", "spa", "fra", "ita"];

/// Cómo instalarlo en Gentoo (se enseña en el informe de `index`).
pub const COMO_INSTALAR: &str = "echo \"app-text/tessdata_best L10N: es fr it en\" \
     | sudo tee /etc/portage/package.use/tesseract\n  \
     sudo emerge --ask app-text/tesseract app-text/tessdata_best";

/// Palabra leída y su caja en la hoja, en fracciones del ancho y alto de la
/// página (0 a 1, origen arriba a la izquierda), tal como se ve la página.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Palabra {
    pub t: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Lo que el OCR ha leído en una página.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PaginaOcr {
    pub texto: String,
    pub palabras: Vec<Palabra>,
}

#[derive(Debug, Clone)]
pub struct Ocr {
    /// Idioma para `-l`, por ejemplo `eng`.
    idiomas: String,
    cache: PathBuf,
}

impl Ocr {
    /// OCR con tesseract si está instalado y tiene alguno de los idiomas.
    pub fn nuevo(cache: &Path) -> Result<Self> {
        let salida = match Command::new("tesseract")
            .arg("--list-langs")
            .stdin(Stdio::null())
            .output()
        {
            Ok(s) => s,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                bail!("no se encuentra `tesseract`")
            }
            Err(e) => return Err(e).context("no se pudo ejecutar `tesseract`"),
        };
        // La lista sale por stdout (o stderr en versiones antiguas)
        let lista = format!(
            "{}\n{}",
            String::from_utf8_lossy(&salida.stdout),
            String::from_utf8_lossy(&salida.stderr)
        );
        let instalados: Vec<&str> = lista.lines().map(str::trim).collect();
        let Some(idioma) = IDIOMAS.into_iter().find(|i| instalados.contains(i)) else {
            bail!(
                "tesseract no tiene ninguno de los idiomas {}",
                IDIOMAS.join(", ")
            );
        };
        Ok(Self {
            idiomas: idioma.to_string(),
            cache: cache.to_path_buf(),
        })
    }

    /// Idioma que se usa (`eng`).
    pub fn idiomas(&self) -> &str {
        &self.idiomas
    }

    /// Página (desde 1) de la caché, o leyéndola con OCR y guardándola.
    pub fn pagina(&self, pdf: &Path, numero: u64) -> Result<PaginaOcr> {
        let guardado = self.ruta_cache(pdf)?.join(format!("{numero}.json"));
        if let Some(p) = leer_guardada(&guardado) {
            return Ok(p);
        }
        let pagina = self.leer(pdf, numero)?;
        if let Some(dir) = guardado.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("no se pudo crear {}", dir.display()))?;
        }
        // Escribir y renombrar: nunca queda en la caché una página a medias.
        let temporal = guardado.with_extension("tmp");
        std::fs::write(&temporal, serde_json::to_vec(&pagina)?)?;
        std::fs::rename(&temporal, &guardado)?;
        Ok(pagina)
    }

    /// Páginas de un PDF que ya están en la caché, sin ejecutar nada.
    pub fn guardadas(&self, pdf: &Path) -> Result<Vec<(u64, PaginaOcr)>> {
        let dir = self.ruta_cache(pdf)?;
        let Ok(entradas) = std::fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut paginas: Vec<(u64, PaginaOcr)> = entradas
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let ruta = e.path();
                let n: u64 = ruta
                    .file_name()?
                    .to_str()?
                    .strip_suffix(".json")?
                    .parse()
                    .ok()?;
                Some((n, leer_guardada(&ruta)?))
            })
            .collect();
        paginas.sort_by_key(|(n, _)| *n);
        Ok(paginas)
    }

    /// Carpeta de la caché para un PDF: depende de su ruta, tamaño y fecha
    /// (si el PDF cambia, se vuelve a leer) y de cómo se hace el OCR.
    fn ruta_cache(&self, pdf: &Path) -> Result<PathBuf> {
        let meta =
            std::fs::metadata(pdf).with_context(|| format!("no se pudo leer {}", pdf.display()))?;
        let mut h = DefaultHasher::new();
        pdf.canonicalize()
            .unwrap_or_else(|_| pdf.to_path_buf())
            .hash(&mut h);
        meta.len().hash(&mut h);
        meta.modified().ok().hash(&mut h);
        VERSION.hash(&mut h);
        PPP.hash(&mut h);
        self.idiomas.hash(&mut h);
        Ok(self.cache.join(format!("{:016x}", h.finish())))
    }

    fn leer(&self, pdf: &Path, numero: u64) -> Result<PaginaOcr> {
        let tmp = tempfile::tempdir().context("no se pudo crear una carpeta temporal")?;
        let base = tmp.path().join("p");
        let n = numero.to_string();
        let estado = Command::new("pdftoppm")
            .args([
                "-r",
                &PPP.to_string(),
                "-gray",
                "-singlefile",
                "-f",
                &n,
                "-l",
                &n,
            ])
            .arg(pdf)
            .arg(&base)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .context("no se pudo ejecutar `pdftoppm`")?;
        if !estado.status.success() {
            bail!(
                "pdftoppm falló en la página {numero}: {}",
                String::from_utf8_lossy(&estado.stderr).trim()
            );
        }
        let recta = base.with_extension("pgm");
        let girada = tmp.path().join("g.pgm");
        let imagen = std::fs::read(&recta).context("pdftoppm no dejó la imagen")?;
        let (ancho, alto, _) = cabecera_pgm(&imagen)?;
        std::fs::write(&girada, girar_pgm(&imagen)?)?;

        let tamano = (ancho as f32, alto as f32);
        let (mut texto, mut palabras) = leer_tsv(&self.tesseract(&recta)?, false, tamano);
        let (vertical, giradas) = leer_tsv(&self.tesseract(&girada)?, true, tamano);
        if !vertical.trim().is_empty() {
            texto.push('\n');
            texto.push_str(&vertical);
        }
        palabras.extend(giradas);
        Ok(PaginaOcr { texto, palabras })
    }

    /// Salida TSV de tesseract: una fila por palabra con su caja en píxeles.
    fn tesseract(&self, imagen: &Path) -> Result<String> {
        let salida = Command::new("tesseract")
            .arg(imagen)
            .arg("stdout")
            .args(["-l", &self.idiomas])
            // Texto disperso: etiquetas sueltas por toda la hoja, no párrafos
            .args(["--psm", "11"])
            .args(["--dpi", &PPP.to_string()])
            .arg("tsv")
            // Varias páginas en paralelo: cada tesseract con un solo hilo
            .env("OMP_THREAD_LIMIT", "1")
            .stdin(Stdio::null())
            .output()
            .context("no se pudo ejecutar `tesseract`")?;
        if !salida.status.success() {
            bail!(
                "tesseract falló: {}",
                String::from_utf8_lossy(&salida.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&salida.stdout).into_owned())
    }
}

fn leer_guardada(ruta: &Path) -> Option<PaginaOcr> {
    serde_json::from_slice(&std::fs::read(ruta).ok()?).ok()
}

/// Texto (una línea por renglón de tesseract) y palabras con su caja en
/// fracciones de la página original. `girada`: la imagen se giró 90° en
/// sentido horario antes del OCR; las cajas se devuelven a la página recta.
/// `tamano`: ancho y alto en píxeles de la imagen original (sin girar).
fn leer_tsv(tsv: &str, girada: bool, (ancho, alto): (f32, f32)) -> (String, Vec<Palabra>) {
    let mut lineas: Vec<String> = Vec::new();
    let mut palabras = Vec::new();
    let mut renglon = None;
    for fila in tsv.lines().skip(1) {
        let c: Vec<&str> = fila.split('\t').collect();
        // level page block par line word left top width height conf text
        if c.len() < 12 || c[0] != "5" {
            continue;
        }
        let t = c[11].trim();
        if t.is_empty() {
            continue;
        }
        let num = |i: usize| c[i].parse::<f32>().unwrap_or(0.0);
        let (l, a, w, h) = (num(6), num(7), num(8), num(9));
        // Girada en horario: el píxel (x', y') de la girada es el (y', alto-1-x')
        // de la recta. Una caja de la girada pasa a ser:
        let (x, y, w, h) = if girada {
            (a, alto - (l + w), h, w)
        } else {
            (l, a, w, h)
        };
        palabras.push(Palabra {
            t: t.to_string(),
            x: x / ancho,
            y: y / alto,
            w: w / ancho,
            h: h / alto,
        });
        let clave = (c[2], c[3], c[4]);
        if renglon == Some(clave) {
            if let Some(ultima) = lineas.last_mut() {
                ultima.push(' ');
                ultima.push_str(t);
            }
        } else {
            lineas.push(t.to_string());
            renglon = Some(clave);
        }
    }
    (lineas.join("\n"), palabras)
}

/// Letras que el OCR lee donde había una cifra: `MS` era `M5`, `IA` era `1A`.
fn letra_por_cifra(c: char) -> Option<char> {
    match c {
        'S' | 's' => Some('5'),
        'I' | 'l' | 'L' => Some('1'),
        'O' | 'o' => Some('0'),
        'Z' | 'z' => Some('2'),
        _ => None,
    }
}

/// Corrige las confusiones típicas del OCR en un código con barras de
/// esquema hidráulico (`MS/EV/2` -> `M5/EV/2`, `M4/EV/IA` -> `M4/EV/1A`):
/// - primer tramo de letra + una letra confundible: la segunda es cifra;
/// - del tercer tramo en adelante (el número): el primer carácter es cifra.
///
/// None si no es un código así o no hay nada que corregir.
pub fn corregir(palabra: &str) -> Option<String> {
    let p = palabra.trim_matches(|c: char| !c.is_alphanumeric());
    if !p.contains('/') || p.contains(':') || !p.starts_with(|c: char| c.is_alphabetic()) {
        return None;
    }
    let mut tramos: Vec<String> = p.split('/').map(str::to_string).collect();
    if tramos.len() < 2 {
        return None;
    }
    let primero: Vec<char> = tramos[0].chars().collect();
    if let [a, b] = primero[..]
        && a.is_alphabetic()
        && let Some(d) = letra_por_cifra(b)
    {
        tramos[0] = format!("{a}{d}");
    }
    for t in tramos.iter_mut().skip(2) {
        let mut cs = t.chars();
        if let Some(d) = cs.next().and_then(letra_por_cifra) {
            *t = format!("{d}{}", cs.as_str());
        }
    }
    let corregida = tramos.join("/");
    (corregida != p).then_some(corregida)
}

impl PaginaOcr {
    /// Texto para el índice: lo leído y, al final, las correcciones de los
    /// códigos mal leídos (así `M5/EV/2` encuentra lo que se leyó `MS/EV/2`).
    pub fn texto_indice(&self) -> String {
        let mut texto = self.texto.clone();
        for c in self.palabras.iter().filter_map(|p| corregir(&p.t)) {
            texto.push('\n');
            texto.push_str(&c);
        }
        texto
    }
}

/// Palabras de la página que coinciden con algún término de la búsqueda,
/// con las mismas reglas que el buscador (`KM3` marca `-KM3`, `I:2` marca
/// `I:2.1/A+`), ordenadas de arriba abajo y de izquierda a derecha.
pub fn marcas(pagina: &PaginaOcr, terminos: &[String]) -> Vec<Palabra> {
    let mut salida: Vec<Palabra> = pagina
        .palabras
        .iter()
        .filter(|p| {
            let coincide = |t: &str| {
                tokens::tokens_indice(t)
                    .iter()
                    .any(|tk| terminos.contains(&tk.text))
            };
            coincide(&p.t) || corregir(&p.t).is_some_and(|c| coincide(&c))
        })
        .cloned()
        .collect();
    salida.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    salida
}

/// Carpeta de la caché de OCR por defecto: ~/.cache/archivman/ocr
pub fn cache_por_defecto() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_default()
        .join("archivman")
        .join("ocr")
}

/// Cabecera de un PGM binario (P5, 8 bits): ancho, alto y dónde empiezan
/// los píxeles.
fn cabecera_pgm(datos: &[u8]) -> Result<(usize, usize, usize)> {
    // P5, ancho, alto, máximo (con posibles comentarios #)
    let mut campos = Vec::new();
    let mut i = 0;
    while campos.len() < 4 {
        while i < datos.len() && datos[i].is_ascii_whitespace() {
            i += 1;
        }
        if datos.get(i) == Some(&b'#') {
            while i < datos.len() && datos[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let ini = i;
        while i < datos.len() && !datos[i].is_ascii_whitespace() {
            i += 1;
        }
        if ini == i {
            bail!("imagen PGM incompleta");
        }
        campos.push(std::str::from_utf8(&datos[ini..i])?.to_string());
    }
    if campos[0] != "P5" || campos[3] != "255" {
        bail!("imagen PGM no soportada ({} {})", campos[0], campos[3]);
    }
    // un solo espacio tras el máximo
    Ok((campos[1].parse()?, campos[2].parse()?, i + 1))
}

/// Gira 90° en sentido horario una imagen PGM binaria (P5, 8 bits): el
/// texto escrito de abajo arriba queda horizontal.
fn girar_pgm(datos: &[u8]) -> Result<Vec<u8>> {
    let (ancho, alto, inicio) = cabecera_pgm(datos)?;
    let pixeles = datos
        .get(inicio..inicio + ancho * alto)
        .context("imagen PGM más corta de lo que dice")?;
    let mut salida = format!("P5\n{alto} {ancho}\n255\n").into_bytes();
    salida.reserve(ancho * alto);
    // Fila y de la girada = columna y de la original, de abajo arriba
    for y in 0..ancho {
        for x in 0..alto {
            salida.push(pixeles[(alto - 1 - x) * ancho + y]);
        }
    }
    Ok(salida)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gira_pgm_en_sentido_horario() {
        // 3x2:  a b c      girada 2x3:  d a
        //       d e f                   e b
        //                               f c
        let mut pgm = b"P5\n# comentario\n3 2\n255\n".to_vec();
        pgm.extend_from_slice(b"abcdef");
        let girada = girar_pgm(&pgm).unwrap();
        assert_eq!(girada, b"P5\n2 3\n255\ndaebfc");
        assert!(girar_pgm(b"P5\n3 2\n255\nab").is_err());
        assert!(girar_pgm(b"P6\n1 1\n255\nabc").is_err());
    }

    const CABECERA: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n";

    #[test]
    fn tsv_da_texto_por_renglones_y_cajas() {
        let tsv = format!(
            "{CABECERA}\
             1\t1\t0\t0\t0\t0\t0\t0\t1000\t500\t-1\t\n\
             5\t1\t1\t1\t1\t1\t100\t50\t200\t20\t95\tValvula\n\
             5\t1\t1\t1\t1\t2\t320\t50\t100\t20\t96\tY77\n\
             5\t1\t2\t1\t1\t1\t100\t400\t100\t20\t90\t-KM9\n\
             5\t1\t2\t1\t1\t2\t0\t0\t0\t0\t-1\t \n"
        );
        let (texto, palabras) = leer_tsv(&tsv, false, (1000.0, 500.0));
        assert_eq!(texto, "Valvula Y77\n-KM9");
        assert_eq!(palabras.len(), 3);
        assert_eq!(
            palabras[1],
            Palabra {
                t: "Y77".into(),
                x: 0.32,
                y: 0.1,
                w: 0.1,
                h: 0.04
            }
        );
    }

    #[test]
    fn caja_de_la_pasada_girada_vuelve_a_la_hoja_recta() {
        // Hoja recta 1000x500. Texto vertical (de abajo arriba) en la
        // columna x=100..120, filas y=300..400. Girada en horario mide
        // 500x1000 y ese texto queda horizontal en x'=100..200, y'=100..120.
        let tsv = format!("{CABECERA}5\t1\t1\t1\t1\t1\t100\t100\t100\t20\t90\t-S55\n");
        let (_, p) = leer_tsv(&tsv, true, (1000.0, 500.0));
        let p = &p[0];
        assert_eq!((p.x, p.w), (0.1, 0.02)); // x 100, ancho 20 de 1000
        assert_eq!((p.y, p.h), (0.6, 0.2)); // y 300, alto 100 de 500
    }

    #[test]
    fn corrige_confusiones_del_ocr_en_codigos() {
        let c = |p: &str| corregir(p);
        assert_eq!(c("MS/EV/2").as_deref(), Some("M5/EV/2"));
        assert_eq!(c("MS/PS/1").as_deref(), Some("M5/PS/1"));
        assert_eq!(c("M4/EV/IA").as_deref(), Some("M4/EV/1A"));
        assert_eq!(c("MS/VP/L").as_deref(), Some("M5/VP/1"));
        assert_eq!(c("(MS/FC/3)").as_deref(), Some("M5/FC/3"));
        // Bien leídos o que no son códigos: nada
        assert_eq!(c("M4/EV/3A"), None);
        assert_eq!(c("M2/TRP"), None);
        assert_eq!(c("MS"), None);
        assert_eq!(c("l/min"), None);
        assert_eq!(c("I:2.1/A"), None);
        // Tramo largo con letras (TRC, PS): no se toca
        assert_eq!(c("M4/PS/2"), None);
    }

    #[test]
    fn el_texto_del_indice_lleva_las_correcciones() {
        let pagina = PaginaOcr {
            texto: "Valvula MS/EV/2".into(),
            palabras: vec![Palabra {
                t: "MS/EV/2".into(),
                x: 0.5,
                y: 0.5,
                w: 0.1,
                h: 0.02,
            }],
        };
        assert_eq!(pagina.texto_indice(), "Valvula MS/EV/2\nM5/EV/2");
        // y se marca al buscar la buena
        let m = marcas(&pagina, &tokens::terminos_consulta("M5"));
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn marca_con_las_reglas_del_buscador() {
        let p = |t: &str, y: f32| Palabra {
            t: t.into(),
            x: 0.0,
            y,
            w: 0.1,
            h: 0.1,
        };
        let pagina = PaginaOcr {
            texto: String::new(),
            palabras: vec![
                p("-KM30", 0.1),
                p("I:2.1/A+", 0.5),
                p("-KM3", 0.2),
                p("I:20.1/A", 0.6),
            ],
        };
        let t = |q: &str| -> Vec<String> {
            marcas(&pagina, &tokens::terminos_consulta(q))
                .into_iter()
                .map(|p| p.t)
                .collect()
        };
        assert_eq!(t("KM3"), ["-KM3"]);
        assert_eq!(t("i:2"), ["I:2.1/A+"]);
        assert_eq!(t("km3 i:2"), ["-KM3", "I:2.1/A+"]);
        assert!(t("Y12").is_empty());
    }
}
