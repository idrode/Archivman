//! Tokenizador propio para esquemas eléctricos e hidráulicos.
//!
//! Reglas (sin distinguir mayúsculas ni acentos):
//! - Una referencia es una sola palabra: `X1:15` -> `x1:15`; nunca `15` suelto.
//! - El guion inicial de producto no cuenta: `-KM3` -> `km3`.
//! - Bornes: `X1:15` da también `x1`; `-KM3:A1` da también `km3`.
//! - Designaciones IEC 81346: `=A1+P2-KM3` da la entera y cada tramo seguido
//!   (`=a1`, `=a1+p2`, `+p2`, `+p2-km3`, `km3`...).
//! - Direcciones de PLC: `%Q1.2` da `%q1.2` y `q1.2`. Las de Allen-Bradley
//!   dan también sus prefijos: `I:13.1/11` da `i:13.1` e `i:13` (nunca `i`).
//! - Palabras con guion (`prensa-15`, `électro-vanne`) dan la entera y sus partes.
//!
//! Al indexar se emiten todas las variantes en la misma posición. Al buscar,
//! cada palabra de la consulta da un solo término: el más específico.

use std::ops::Range;

use tantivy::tokenizer::{TextAnalyzer, Token, TokenStream, Tokenizer};

/// Nombre con el que se registra el tokenizador del texto de las páginas.
pub const TEXTO: &str = "archivman_texto";
/// Nombre con el que se registra el tokenizador del nombre de la máquina.
pub const MAQUINA: &str = "archivman_maquina";

/// Pasa a minúsculas y quita acentos (español, francés e italiano).
pub fn normalizar(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    for c in texto.chars().flat_map(char::to_lowercase) {
        match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => salida.push('a'),
            'é' | 'è' | 'ê' | 'ë' => salida.push('e'),
            'í' | 'ì' | 'î' | 'ï' => salida.push('i'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => salida.push('o'),
            'ú' | 'ù' | 'û' | 'ü' => salida.push('u'),
            'ñ' => salida.push('n'),
            'ç' => salida.push('c'),
            'ý' | 'ÿ' => salida.push('y'),
            'œ' => salida.push_str("oe"),
            'æ' => salida.push_str("ae"),
            // Guion invisible (U+00AD): EPLAN lo usa en títulos como «Butt­end».
            '\u{ad}' => salida.push('-'),
            _ => salida.push(c),
        }
    }
    salida
}

const PREFIJOS: [char; 4] = ['-', '=', '+', '%'];

fn es_separador(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '(' | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '<'
                | '>'
                | '"'
                | '\''
                | '’'
                | '‘'
                | '`'
                | '«'
                | '»'
                | '“'
                | '”'
                | ';'
                | '!'
                | '?'
                | '|'
                | '–'
                | '—'
                | '…'
                | '·'
                | '•'
        )
}

/// Trozos de texto entre separadores, ya recortados. Devuelve rangos de bytes.
fn trozos(texto: &str) -> Vec<Range<usize>> {
    let caracteres: Vec<(usize, char)> = texto.char_indices().collect();
    let mut rangos = Vec::new();
    let mut inicio: Option<usize> = None;
    for (i, &(byte, c)) in caracteres.iter().enumerate() {
        // La coma solo separa si no está entre dos cifras (7,5 es un número).
        let coma_suelta = c == ','
            && !(i > 0
                && caracteres[i - 1].1.is_ascii_digit()
                && caracteres.get(i + 1).is_some_and(|x| x.1.is_ascii_digit()));
        // Dos barras seguidas empiezan una referencia cruzada pegada a lo
        // anterior: `I:5.4-//13.08` son `I:5.4` y `13.08`.
        let doble_barra = c == '/'
            && (caracteres.get(i + 1).is_some_and(|x| x.1 == '/')
                || (i > 0 && caracteres[i - 1].1 == '/'));
        if es_separador(c) || coma_suelta || doble_barra {
            if let Some(ini) = inicio.take() {
                rangos.push(ini..byte);
            }
        } else if inicio.is_none() {
            inicio = Some(byte);
        }
    }
    if let Some(ini) = inicio {
        rangos.push(ini..texto.len());
    }
    rangos
        .into_iter()
        .filter_map(|r| recortar(texto, r))
        .collect()
}

/// Quita puntuación al principio (salvo prefijos de designación) y al final.
fn recortar(texto: &str, rango: Range<usize>) -> Option<Range<usize>> {
    let trozo = &texto[rango.clone()];
    let sin_final = trozo.trim_end_matches(|c: char| !c.is_alphanumeric());
    let resto =
        sin_final.trim_start_matches(|c: char| !c.is_alphanumeric() && !PREFIJOS.contains(&c));
    if !resto.chars().any(char::is_alphanumeric) {
        return None;
    }
    let ini = rango.start + (sin_final.len() - resto.len());
    Some(ini..ini + resto.len())
}

fn tiene_alfanumerico(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}

fn quitar_guion(s: &str) -> &str {
    s.strip_prefix('-').unwrap_or(s)
}

enum Clase {
    /// Palabra normal: `motor`, `l/min`.
    Palabra,
    /// Palabra con guion cuya primera parte son letras: `prensa-15`.
    Compuesta,
    /// Referencia: contiene cifras o empieza por - = + %.
    Referencia,
}

fn clasificar(n: &str) -> Clase {
    let empieza_prefijo = n.starts_with(PREFIJOS);
    if !empieza_prefijo && n.contains('-') {
        let primera = n.split('-').next().unwrap_or("");
        if primera.chars().count() >= 3 && primera.chars().all(char::is_alphabetic) {
            return Clase::Compuesta;
        }
    }
    if empieza_prefijo || n.chars().any(|c| c.is_ascii_digit()) {
        Clase::Referencia
    } else {
        Clase::Palabra
    }
}

/// Archivo de una dirección de Allen-Bradley: una letra y como mucho dos
/// cifras (`i`, `o`, `b3`, `n7`).
fn es_archivo_ab(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_ascii_alphabetic())
        && s.len() <= 3
        && c.all(|c| c.is_ascii_digit())
}

/// Dirección de PLC de Allen-Bradley (`i:13.1/11`, `i:2.1/ab1`, `o:2.0`,
/// `b3:1/5`): archivo, dos puntos y palabra con `.` o `/`. Devuelve la
/// entera, sus prefijos (`i:13.1`, `i:13`) y el archivo con dos puntos
/// (`i:`). Sin `.` ni `/` (`x1:15`) es un borne.
fn direccion_ab(n: &str) -> Option<Vec<String>> {
    let (archivo, resto) = n.split_once(':')?;
    let archivo_ok = es_archivo_ab(archivo);
    // palabra[.subelemento][/bit]: palabra y subelemento en cifras; el bit
    // puede llevar letras (`/a`, `/ab1`: canales de una tarjeta)
    let cifras = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let alfanumerico = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric());
    let (sin_bit, bit) = match resto.split_once('/') {
        Some((a, b)) => (a, Some(b)),
        None => (resto, None),
    };
    let (palabra, sub) = match sin_bit.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (sin_bit, None),
    };
    let resto_ok = cifras(palabra)
        && sub.is_none_or(cifras)
        && bit.is_none_or(alfanumerico)
        && (sub.is_some() || bit.is_some());
    if !archivo_ok || !resto_ok {
        return None;
    }
    let mut salida = vec![n.to_string()];
    if let Some((antes, _)) = n.split_once('/') {
        salida.push(antes.to_string());
    }
    if let Some((antes, _)) = n.split_once('.') {
        salida.push(antes.to_string());
    }
    salida.push(format!("{archivo}:"));
    Some(salida)
}

/// Código con barras de los esquemas hidráulicos (`m4/ev/3a`: máquina 4,
/// electroválvula, 3A): da el entero y cada tramo seguido que empiece por
/// letra (`m4`, `m4/ev`, `ev`, `ev/3a`), nunca un número suelto (`3a`).
/// Solo si empieza por letra y no lleva `:` (`15/20` o `x1:15/a` no lo son).
fn codigo_con_barras(n: &str) -> Option<Vec<String>> {
    if !n.contains('/') || n.contains(':') || !n.starts_with(|c: char| c.is_alphabetic()) {
        return None;
    }
    let tramos: Vec<&str> = n.split('/').collect();
    if tramos.iter().any(|t| !t.chars().any(char::is_alphanumeric)) {
        return None;
    }
    let mut salida = vec![n.to_string()];
    for i in 0..tramos.len() {
        if !tramos[i].starts_with(|c: char| c.is_alphabetic()) {
            continue;
        }
        for j in i..tramos.len() {
            let t = tramos[i..=j].join("/");
            if !salida.contains(&t) {
                salida.push(t);
            }
        }
    }
    Some(salida)
}

/// Variantes de una referencia normalizada (la primera es la principal).
fn variantes_referencia(n: &str) -> Vec<String> {
    let principal = quitar_guion(n).to_string();
    if let Some(ab) = direccion_ab(&principal) {
        return ab;
    }
    if let Some(tramos) = codigo_con_barras(&principal) {
        return tramos;
    }
    let mut salida = vec![principal.clone()];
    let mut bases = vec![principal.clone()];
    if let Some(sin_pct) = principal.strip_prefix('%') {
        bases.push(sin_pct.to_string());
    }
    for base in bases {
        let (cuerpo, borne) = match base.split_once(':') {
            Some((c, b)) if tiene_alfanumerico(b) => (c, Some(b)),
            Some((c, _)) => (c, None),
            None => (base.as_str(), None),
        };
        // Cortes de tramo: posiciones de = + - que no están al principio.
        let mut cortes: Vec<usize> = vec![0];
        cortes.extend(
            cuerpo
                .char_indices()
                .filter(|&(i, c)| i > 0 && matches!(c, '=' | '+' | '-'))
                .map(|(i, _)| i),
        );
        cortes.push(cuerpo.len());
        let ultimo = cortes.len() - 2;
        for i in 0..=ultimo {
            for j in i..=ultimo {
                let tramo = quitar_guion(&cuerpo[cortes[i]..cortes[j + 1]]);
                if !tiene_alfanumerico(tramo) {
                    continue;
                }
                salida.push(tramo.to_string());
                if let (Some(b), true) = (borne, j == ultimo) {
                    salida.push(format!("{tramo}:{b}"));
                }
            }
        }
    }
    let mut vistos = std::collections::HashSet::new();
    salida.retain(|t| vistos.insert(t.clone()));
    salida
}

/// Términos que se indexan para un trozo normalizado.
fn terminos_indice(n: &str) -> Vec<String> {
    match clasificar(n) {
        Clase::Palabra => vec![n.to_string()],
        Clase::Compuesta => {
            let mut v = vec![n.to_string()];
            v.extend(
                n.split('-')
                    .filter(|p| tiene_alfanumerico(p))
                    .map(str::to_string),
            );
            v
        }
        Clase::Referencia => variantes_referencia(n),
    }
}

/// Términos que se buscan para un trozo normalizado de la consulta.
fn terminos_consulta_trozo(n: &str) -> Vec<String> {
    match clasificar(n) {
        Clase::Palabra => vec![n.to_string()],
        Clase::Compuesta => n
            .split('-')
            .filter(|p| tiene_alfanumerico(p))
            .map(str::to_string)
            .collect(),
        Clase::Referencia => vec![quitar_guion(n).to_string()],
    }
}

/// ¿Es el término de consulta un elemento del esquema (`km3`, `y12`, `s1`,
/// `q1.2`, `%q1.2`, `=a1+p2-km3`)? Una referencia con alguna letra: los
/// números solos (`15`) y las palabras no cuentan. Es lo único que se busca
/// en los documentos de funcionamiento.
pub fn es_elemento(termino: &str) -> bool {
    matches!(clasificar(termino), Clase::Referencia) && termino.chars().any(char::is_alphabetic)
}

/// Tokens de indexado: (término, rango de bytes en el texto original, posición).
pub fn tokens_indice(texto: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    for (posicion, rango) in trozos(texto).into_iter().enumerate() {
        let n = normalizar(&texto[rango.clone()]);
        for termino in terminos_indice(&n) {
            tokens.push(Token {
                offset_from: rango.start,
                offset_to: rango.end,
                position: posicion,
                text: termino,
                position_length: 1,
            });
        }
    }
    tokens
}

/// Términos de una consulta, en orden. Ninguna sintaxis especial: `-`, `:`,
/// `+` o `campo:valor` son parte de la referencia buscada.
/// `i:` o `O:` escritos solos (una letra y dos puntos) buscan todas las
/// direcciones de PLC de ese archivo, como cuando se va escribiendo `i:2.1`.
pub fn terminos_consulta(consulta: &str) -> Vec<String> {
    trozos(consulta)
        .into_iter()
        .flat_map(|r| {
            let n = normalizar(&consulta[r.clone()]);
            let archivo_solo = consulta[r.end..].starts_with(':')
                && consulta[r.end + 1..]
                    .chars()
                    .next()
                    .is_none_or(|c| es_separador(c) || c == ':')
                && n.chars().count() == 1
                && es_archivo_ab(&n);
            if archivo_solo {
                vec![format!("{n}:")]
            } else {
                terminos_consulta_trozo(&n)
            }
        })
        .collect()
}

/// Tokens del nombre de la carpeta. Se trocea por todo lo que no es letra o
/// cifra y entre letras y cifras (`prensa15` -> `prensa`, `15`), y además se
/// emite el nombre todo junto (`prensa15`) en la primera posición. Así
/// `prensa 15`, `prensa-15` y `prensa15` encuentran `prensa15` y `prensa-15`.
pub fn tokens_maquina(nombre: &str) -> Vec<Token> {
    let mut rangos: Vec<Range<usize>> = Vec::new();
    let mut inicio: Option<(usize, bool)> = None; // (byte, es cifra)
    for (i, c) in nombre.char_indices() {
        if c.is_alphanumeric() {
            let cifra = c.is_numeric();
            match inicio {
                Some((ini, tipo)) if tipo != cifra => {
                    rangos.push(ini..i);
                    inicio = Some((i, cifra));
                }
                None => inicio = Some((i, cifra)),
                _ => {}
            }
        } else if let Some((ini, _)) = inicio.take() {
            rangos.push(ini..i);
        }
    }
    if let Some((ini, _)) = inicio {
        rangos.push(ini..nombre.len());
    }
    let mut tokens: Vec<Token> = rangos
        .iter()
        .enumerate()
        .map(|(posicion, r)| Token {
            offset_from: r.start,
            offset_to: r.end,
            position: posicion,
            text: normalizar(&nombre[r.clone()]),
            position_length: 1,
        })
        .collect();
    if tokens.len() > 1 {
        let junto: String = tokens.iter().map(|t| t.text.as_str()).collect();
        tokens.insert(
            1,
            Token {
                offset_from: rangos[0].start,
                offset_to: rangos[rangos.len() - 1].end,
                position: 0,
                text: junto,
                position_length: 1,
            },
        );
    }
    tokens
}

/// Nombre de máquina reducido a letras y cifras sin acentos: `Prensa-15`,
/// `prensa 15` y `prensa15` dan `prensa15`. Sirve para elegir la carpeta.
pub fn clave_maquina(nombre: &str) -> String {
    normalizar(nombre)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

#[derive(Clone)]
pub struct TokenizadorTexto;

#[derive(Clone)]
pub struct TokenizadorMaquina;

pub struct ListaTokens {
    tokens: Vec<Token>,
    actual: usize,
}

impl TokenStream for ListaTokens {
    fn advance(&mut self) -> bool {
        if self.actual < self.tokens.len() {
            self.actual += 1;
            true
        } else {
            false
        }
    }
    fn token(&self) -> &Token {
        &self.tokens[self.actual - 1]
    }
    fn token_mut(&mut self) -> &mut Token {
        &mut self.tokens[self.actual - 1]
    }
}

impl Tokenizer for TokenizadorTexto {
    type TokenStream<'a> = ListaTokens;
    fn token_stream<'a>(&'a mut self, texto: &'a str) -> ListaTokens {
        ListaTokens {
            tokens: tokens_indice(texto),
            actual: 0,
        }
    }
}

impl Tokenizer for TokenizadorMaquina {
    type TokenStream<'a> = ListaTokens;
    fn token_stream<'a>(&'a mut self, texto: &'a str) -> ListaTokens {
        ListaTokens {
            tokens: tokens_maquina(texto),
            actual: 0,
        }
    }
}

/// Registra los dos tokenizadores en un índice (al crearlo y al abrirlo).
pub fn registrar(indice: &tantivy::Index) {
    let gestor = indice.tokenizers();
    gestor.register(TEXTO, TextAnalyzer::from(TokenizadorTexto));
    gestor.register(MAQUINA, TextAnalyzer::from(TokenizadorMaquina));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indice(texto: &str) -> Vec<String> {
        tokens_indice(texto).into_iter().map(|t| t.text).collect()
    }

    fn tiene(texto: &str, esperados: &[&str]) {
        let t = indice(texto);
        for e in esperados {
            assert!(
                t.iter().any(|x| x == e),
                "{texto:?} debería dar {e:?}: {t:?}"
            );
        }
    }

    fn no_tiene(texto: &str, prohibidos: &[&str]) {
        let t = indice(texto);
        for p in prohibidos {
            assert!(
                !t.iter().any(|x| x == p),
                "{texto:?} no debe dar {p:?}: {t:?}"
            );
        }
    }

    #[test]
    fn referencias_simples_enteras() {
        assert_eq!(indice("Contactor -KM3."), ["contactor", "km3"]);
        assert_eq!(indice("Y12"), ["y12"]);
        assert_eq!(indice("Q1.2,"), ["q1.2"]);
        assert_eq!(indice("15"), ["15"]);
        no_tiene("Q1.2", &["q1", "2"]);
        no_tiene("-KM30", &["km3"]);
    }

    #[test]
    fn bornes_dan_aparato_pero_nunca_numero_suelto() {
        assert_eq!(indice("X1:15"), ["x1:15", "x1"]);
        no_tiene("X1:15", &["15"]);
        assert_eq!(indice("-KM3:A1"), ["km3:a1", "km3"]);
        no_tiene("-KM3:A1", &["a1"]);
        // Dos puntos al final no son un borne
        assert_eq!(indice("Borne X1:"), ["borne", "x1"]);
    }

    #[test]
    fn designaciones_iec() {
        tiene(
            "=A1+P2-KM3",
            &["=a1+p2-km3", "+p2-km3", "km3", "=a1", "=a1+p2", "+p2"],
        );
        no_tiene("=A1+P2-KM3", &["a1", "p2", "km30", "-km3"]);
        tiene("=A1+P2-KM3:13", &["=a1+p2-km3:13", "km3:13", "km3"]);
        no_tiene("=A1+P2-KM3:13", &["13"]);
        no_tiene("=A1+P2-KM30", &["km3", "+p2-km3"]);
    }

    #[test]
    fn direcciones_plc_con_y_sin_porcentaje() {
        assert_eq!(indice("%Q1.2"), ["%q1.2", "q1.2"]);
        assert_eq!(indice("%I0.0"), ["%i0.0", "i0.0"]);
        no_tiene("%Q1.20", &["q1.2"]);
        no_tiene("Q1.2", &["%q1.2"]);
    }

    #[test]
    fn acentos_y_mayusculas() {
        assert_eq!(indice("ELECTROVÁLVULA"), ["electrovalvula"]);
        assert_eq!(indice("l'Électrovanne"), ["l", "electrovanne"]);
        assert_eq!(indice("muñón œil"), ["munon", "oeil"]);
    }

    #[test]
    fn palabras_con_guion_dan_partes() {
        assert_eq!(indice("prensa-15"), ["prensa-15", "prensa", "15"]);
        assert_eq!(
            indice("électro-vanne"),
            ["electro-vanne", "electro", "vanne"]
        );
    }

    #[test]
    fn numeros_y_puntuacion() {
        assert_eq!(indice("7,5 kW, 24 V"), ["7,5", "kw", "24", "v"]);
        assert_eq!(indice("(Y12) - nota"), ["y12", "nota"]);
        assert_eq!(indice("Hoja 15/20"), ["hoja", "15/20"]);
    }

    #[test]
    fn variantes_en_la_misma_posicion() {
        let t = tokens_indice("borne X1:15 abajo");
        let pos: Vec<_> = t.iter().map(|t| (t.text.as_str(), t.position)).collect();
        assert_eq!(pos, [("borne", 0), ("x1:15", 1), ("x1", 1), ("abajo", 2)]);
        assert_eq!(
            &"borne X1:15 abajo"[t[1].offset_from..t[1].offset_to],
            "X1:15"
        );
    }

    #[test]
    fn consulta_sin_sintaxis_especial() {
        assert_eq!(terminos_consulta("-KM3"), ["km3"]);
        assert_eq!(terminos_consulta("X1:15"), ["x1:15"]);
        assert_eq!(terminos_consulta("=A1+P2-KM3"), ["=a1+p2-km3"]);
        assert_eq!(terminos_consulta("%Q1.2"), ["%q1.2"]);
        assert_eq!(terminos_consulta("texto:Y12"), ["texto:y12"]);
        assert_eq!(terminos_consulta("prensa 15"), ["prensa", "15"]);
        assert_eq!(terminos_consulta("prensa-15"), ["prensa", "15"]);
        assert_eq!(terminos_consulta("Électrovanne"), ["electrovanne"]);
        assert!(terminos_consulta(" - : ").is_empty());
    }

    #[test]
    fn elementos_son_referencias_con_letra() {
        let elementos = |c: &str| -> Vec<bool> {
            terminos_consulta(c)
                .iter()
                .map(|t| es_elemento(t))
                .collect()
        };
        for c in [
            "-KM3",
            "Y12",
            "S1",
            "Q1.2",
            "%Q1.2",
            "X1:15",
            "=A1+P2-KM3",
            "I:13.1/11",
            "M4/EV/3A",
        ] {
            assert_eq!(elementos(c), [true], "{c}");
        }
        for c in [
            "15",
            "1.5",
            "presión",
            "électrovanne",
            "prensa-15",
            "I:",
            "l/min",
        ] {
            assert!(elementos(c).iter().all(|e| !e), "{c}");
        }
    }

    fn maquina(nombre: &str) -> Vec<(String, usize)> {
        tokens_maquina(nombre)
            .into_iter()
            .map(|t| (t.text, t.position))
            .collect()
    }

    #[test]
    fn nombre_de_maquina() {
        let esperado = [("prensa", 0), ("prensa15", 0), ("15", 1)].map(|(t, p)| (t.into(), p));
        assert_eq!(maquina("Prensa-15"), esperado);
        assert_eq!(maquina("prensa15"), esperado);
        assert_eq!(maquina("PRENSA 15"), esperado);
        assert_eq!(maquina("lacados"), [("lacados".into(), 0)]);
        assert_eq!(
            maquina("Línea_2b"),
            [("linea", 0), ("linea2b", 0), ("2", 1), ("b", 2)].map(|(t, p)| (t.into(), p))
        );
    }

    #[test]
    fn clave_de_maquina() {
        for n in ["prensa15", "Prensa-15", "prensa 15", "PRENSA_15"] {
            assert_eq!(clave_maquina(n), "prensa15", "{n}");
        }
        assert_eq!(clave_maquina("Presse-07"), "presse07");
    }

    #[test]
    fn codigos_con_barras_por_tramos() {
        assert_eq!(
            indice("M4/EV/3A"),
            ["m4/ev/3a", "m4", "m4/ev", "ev", "ev/3a"]
        );
        assert_eq!(indice("M5/PS/2"), ["m5/ps/2", "m5", "m5/ps", "ps", "ps/2"]);
        // Barra final (como lee a veces el OCR): se quita
        assert_eq!(indice("M5/TRC/"), ["m5/trc", "m5", "trc"]);
        // Nunca el número suelto, ni números con barra
        no_tiene("M4/EV/3A", &["3a", "3"]);
        no_tiene("M4/EV/3A", &["m4/ev/3"]);
        assert_eq!(indice("Hoja 15/20"), ["hoja", "15/20"]);
        assert_eq!(indice("1500/5A"), ["1500/5a"]);
        // Palabras con barra sin cifras siguen igual
        assert_eq!(indice("caudal l/min"), ["caudal", "l/min"]);
        // Las direcciones de PLC y los bornes no cambian
        assert_eq!(indice("I:2.1/A+"), ["i:2.1/a", "i:2.1", "i:2", "i:"]);
        assert_eq!(terminos_consulta("m4/ev"), ["m4/ev"]);
        assert_eq!(terminos_consulta("EV"), ["ev"]);
    }

    #[test]
    fn direcciones_allen_bradley_con_prefijos() {
        assert_eq!(indice("I:13.1/11"), ["i:13.1/11", "i:13.1", "i:13", "i:"]);
        assert_eq!(indice("O:18.1/13"), ["o:18.1/13", "o:18.1", "o:18", "o:"]);
        assert_eq!(indice("O:2.0"), ["o:2.0", "o:2", "o:"]);
        assert_eq!(indice("B3:1/5"), ["b3:1/5", "b3:1", "b3:"]);
        // Canales con letras y signo, como salen en los esquemas reales
        assert_eq!(indice("I:2.1/A+"), ["i:2.1/a", "i:2.1", "i:2", "i:"]);
        assert_eq!(indice("I:2.1/AB1+"), ["i:2.1/ab1", "i:2.1", "i:2", "i:"]);
        assert_eq!(indice("O:8.2+"), ["o:8.2", "o:8", "o:"]);
        assert_eq!(indice("O:8.2\u{ad}"), ["o:8.2", "o:8", "o:"]);
        no_tiene("I:2.1/A+", &["i", "a", "2.1"]);
        no_tiene("I:20.1/A", &["i:2", "i:2.1"]);
        // nunca la letra suelta ni el número suelto
        no_tiene("I:13.1/11", &["i", "13.1/11", "13.1", "11"]);
        // prefijos exactos: I:13.10/2 no da i:13.1
        no_tiene("I:13.10/2", &["i:13.1"]);
        // bornes y designaciones siguen igual
        assert_eq!(indice("X1:15"), ["x1:15", "x1"]);
        assert_eq!(indice("-KM3:A1"), ["km3:a1", "km3"]);
        assert_eq!(terminos_consulta("I:13.1"), ["i:13.1"]);
        assert_eq!(terminos_consulta("i:2"), ["i:2"]);
        assert_eq!(terminos_consulta("I:2.1/A+"), ["i:2.1/a"]);
    }

    #[test]
    fn referencia_cruzada_pegada() {
        // `//` separa: la dirección se encuentra igual que suelta
        assert_eq!(indice("I:5.4-//13.08"), indice("I:5.4- //13.08"));
        assert!(indice("I:5.4-//13.08").contains(&"i:5.4".to_string()));
        // Una sola barra no separa (dirección Allen-Bradley con bit)
        assert!(indice("I:13.1/11").contains(&"i:13.1/11".to_string()));
    }

    #[test]
    fn letra_y_dos_puntos_busca_el_archivo_de_plc() {
        assert_eq!(terminos_consulta("i:"), ["i:"]);
        assert_eq!(terminos_consulta("O: motor"), ["o:", "motor"]);
        // Con más letras o cifras sigue siendo lo de antes
        assert_eq!(terminos_consulta("X1:"), ["x1"]);
        assert_eq!(terminos_consulta("Borne:"), ["borne"]);
    }

    #[test]
    fn guion_invisible_de_eplan() {
        assert_eq!(indice("Butt\u{ad}end"), ["butt-end", "butt", "end"]);
        assert_eq!(indice("Layout PLC \u{ad} Main"), ["layout", "plc", "main"]);
    }
}
