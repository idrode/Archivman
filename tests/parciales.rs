//! Búsqueda por trozos (`KM3` por `11KM3`, `11Q` por `11QM0`) contra los PDFs
//! inventados de tests/fixtures/parciales (los genera
//! tests/fixtures/generar.py).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archivman::index;
use archivman::search::{self, Busqueda, Opciones};
use archivman::sinonimos::Sinonimos;
use archivman::tipos::Tipo;

struct Fijo {
    _tmp: tempfile::TempDir,
    indice: PathBuf,
}

fn fijo() -> &'static Fijo {
    static FIJO: OnceLock<Fijo> = OnceLock::new();
    FIJO.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let indice = tmp.path().join("indice");
        let datos = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/parciales");
        index::indexar(&datos, &indice).expect("indexar fixtures de parciales");
        Fijo { _tmp: tmp, indice }
    })
}

fn con(
    consulta: &str,
    maquina: Option<&str>,
    dentro: Option<&str>,
    tipo: Option<Tipo>,
) -> Busqueda {
    let sinonimos = Sinonimos::por_defecto();
    let op = Opciones {
        maquina,
        dentro,
        tipo,
        sinonimos: &sinonimos,
        erratas: true,
        parciales: true,
        limite: 100,
    };
    search::buscar_con(&fijo().indice, consulta, &op).unwrap()
}

fn linea4(consulta: &str) -> Busqueda {
    con(consulta, Some("linea-4"), None, None)
}

/// Lo que se ha encontrado en lugar de la primera palabra.
fn halladas(b: &Busqueda) -> Vec<&str> {
    b.parciales
        .first()
        .map(|p| p.encontradas.iter().map(String::as_str).collect())
        .unwrap_or_default()
}

/// Páginas del esquema, sin el manual.
fn paginas(b: &Busqueda) -> Vec<u64> {
    let mut p: Vec<u64> = b
        .resultados
        .iter()
        .filter(|r| r.archivo == "electrico.pdf")
        .map(|r| r.pagina)
        .collect();
    p.sort();
    p
}

#[test]
fn resultados_desde_el_principio() {
    // 11 -> 11Q -> 11QM -> 11QM0: siempre la misma hoja
    let b = linea4("11");
    assert_eq!(halladas(&b), ["11KM3", "11QM0"]);
    assert_eq!(paginas(&b), [1]);
    for q in ["11Q", "11QM", "11qm"] {
        let b = linea4(q);
        assert_eq!(halladas(&b), ["11QM0"], "{q}");
        assert_eq!(paginas(&b), [1], "{q}");
    }
    let b = linea4("11QM0");
    assert!(b.parciales.is_empty());
    assert_eq!(paginas(&b), [1]);
    // Y se va afinando: todos los relés y contactores, los contactores, uno
    assert_eq!(paginas(&linea4("K")), [1, 2, 3]);
    let b = linea4("KM");
    assert_eq!(halladas(&b), ["11KM3", "12KM3", "12KM30", "KM3"]);
    assert_eq!(paginas(&b), [1, 2]);
    assert_eq!(paginas(&linea4("12KM3")), [2]);
}

#[test]
fn sin_el_numero_de_hoja() {
    let b = linea4("KM3");
    // Con su número completo: 12KM30 es otro
    assert_eq!(halladas(&b), ["11KM3", "12KM3"]);
    assert_eq!(b.parciales[0].escrita, "KM3");
    assert_eq!(paginas(&b), [1, 2]);
    // Lo que se ha encontrado de verdad, para resaltarlo en el lector
    let hoja1 = b.resultados.iter().find(|r| r.pagina == 1).unwrap();
    assert_eq!(hoja1.equivalentes, ["11km3"]);
    assert!(
        hoja1
            .fragmento
            .iter()
            .any(|t| t.resaltado && t.texto.contains("11KM3"))
    );
    // El KM3 de ejemplo del manual sale, pero detrás
    assert!(b.resultados[2].archivo.ends_with("manual.pdf"));
    assert_eq!(
        search::aviso_parcial(&b.parciales[0]),
        "«KM3» no sale entero en los planos; resultados para 11KM3, 12KM3."
    );
}

#[test]
fn el_numero_a_medias_si_no_hay_otro() {
    let b = linea4("KA1");
    assert_eq!(halladas(&b), ["13KA12"]);
    assert_eq!(paginas(&b), [3]);
}

#[test]
fn entero_solo_cuenta_donde_se_busca() {
    // El torno sí tiene un KM3: en él y en todas a la vez, exacto
    for maquina in [Some("torno-2"), None] {
        let b = con("KM3", maquina, None, None);
        assert!(b.parciales.is_empty(), "{maquina:?}");
        assert!(b.resultados.iter().any(|r| r.maquina == "torno-2"));
        assert!(
            b.resultados
                .iter()
                .all(|r| r.archivo != "electrico.pdf" || r.maquina == "torno-2")
        );
    }
    // En una carpeta, en un PDF o con un tipo, se mira solo ahí
    for dentro in ["linea-4", "linea-4/electrico.pdf"] {
        let b = con("KM3", None, Some(dentro), None);
        assert_eq!(halladas(&b), ["11KM3", "12KM3"], "{dentro}");
    }
    let b = con("KM3", None, Some("linea-4/variadores"), None);
    assert!(b.parciales.is_empty());
    assert_eq!(b.resultados.len(), 1);
    let b = con("KM3", Some("linea-4"), None, Some(Tipo::Manual));
    assert!(b.parciales.is_empty());
}

#[test]
fn palabras_a_medias() {
    let b = linea4("disyun");
    assert_eq!(halladas(&b), ["disyuntor"]);
    assert_eq!(paginas(&b), [1]);
    // Con otra palabra, tienen que estar las dos
    let b = linea4("bom KM3");
    assert_eq!(paginas(&b), [2]);
    // y solo se ofrece el KM3 que está con la bomba
    assert_eq!(b.parciales[0].encontradas, ["bomba"]);
    assert_eq!(b.parciales[1].encontradas, ["12KM3"]);
    // El nombre de la máquina también se va completando
    let b = con("torn", None, None, None);
    assert!(b.resultados.iter().all(|r| r.maquina == "torno-2"));
    assert!(!b.resultados.is_empty());
}

#[test]
fn lo_que_no_es_un_trozo() {
    // M3 es un motor, no el contactor KM3; 3 no es el principio de ninguna
    for q in ["M3", "1KM3", "KM7", "3"] {
        let b = linea4(q);
        assert!(b.resultados.is_empty(), "{q}");
        assert!(b.parciales.is_empty(), "{q}");
    }
    // Las erratas se siguen corrigiendo
    let b = linea4("contacror");
    assert_eq!(b.correcciones[0].buscada, "contactor");
    assert!(b.parciales.is_empty());
}
