//! Tests de indexado y búsqueda contra los PDFs inventados de tests/fixtures.
//! La lista de qué hay en cada página la genera tests/fixtures/generar.py
//! en tests/fixtures/esperado.tsv.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archivman::index::{self, Informe, Pagina};
use archivman::search::{self, Resultado};

type Clave = (String, String, u64);

struct Esperado {
    exacto: BTreeMap<String, BTreeSet<Clave>>,
    primeros: BTreeMap<String, BTreeSet<Clave>>,
    sin_texto: BTreeSet<Clave>,
}

struct Fijo {
    _tmp: tempfile::TempDir,
    indice: PathBuf,
    informe: Informe,
    esperado: Esperado,
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn leer_esperado() -> Esperado {
    let texto = std::fs::read_to_string(fixtures().join("esperado.tsv")).unwrap();
    let mut e = Esperado {
        exacto: BTreeMap::new(),
        primeros: BTreeMap::new(),
        sin_texto: BTreeSet::new(),
    };
    for linea in texto.lines().skip(2) {
        let c: Vec<&str> = linea.split('\t').collect();
        let clave = (c[2].to_string(), c[3].to_string(), c[4].parse().unwrap());
        match c[1] {
            "exacto" => e.exacto.entry(c[0].to_string()).or_default().insert(clave),
            "primeros" => e
                .primeros
                .entry(c[0].to_string())
                .or_default()
                .insert(clave),
            "sin-texto" => e.sin_texto.insert(clave),
            otro => panic!("modo desconocido {otro}"),
        };
    }
    e
}

/// Se indexa una sola vez para todos los tests.
fn fijo() -> &'static Fijo {
    static FIJO: OnceLock<Fijo> = OnceLock::new();
    FIJO.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let indice = tmp.path().join("indice");
        let informe = index::indexar(&fixtures().join("data"), &indice)
            .expect("indexar los fixtures (¿está pdftotext instalado?)");
        Fijo {
            _tmp: tmp,
            indice,
            informe,
            esperado: leer_esperado(),
        }
    })
}

fn clave(r: &Resultado) -> Clave {
    (r.maquina.clone(), r.archivo.clone(), r.pagina)
}

fn buscar(consulta: &str) -> Vec<Resultado> {
    search::buscar(&fijo().indice, consulta, 10_000).unwrap()
}

fn paginas(consulta: &str) -> BTreeSet<Clave> {
    buscar(consulta).iter().map(clave).collect()
}

fn esperado(consulta: &str) -> &'static BTreeSet<Clave> {
    &fijo().esperado.exacto[consulta]
}

#[test]
fn el_informe_cuenta_todo() {
    let f = fijo();
    assert_eq!(f.informe.pdfs, 5);
    assert_eq!(f.informe.paginas, 210);
    assert!(f.informe.errores.is_empty(), "{:?}", f.informe.errores);
}

#[test]
fn paginas_sin_texto_se_listan() {
    let f = fijo();
    let listadas: BTreeSet<Clave> = f
        .informe
        .sin_texto
        .iter()
        .map(
            |Pagina {
                 maquina,
                 archivo,
                 pagina,
             }| (maquina.clone(), archivo.clone(), *pagina),
        )
        .collect();
    assert_eq!(listadas, f.esperado.sin_texto);
    assert_eq!(listadas.len(), 7);
}

/// Cada término vigilado devuelve exactamente sus páginas, ni una más.
#[test]
fn cada_referencia_devuelve_exactamente_sus_paginas() {
    let mut fallos = Vec::new();
    for (consulta, esperadas) in &fijo().esperado.exacto {
        let obtenidas = paginas(consulta);
        if &obtenidas != esperadas {
            let sobran: Vec<_> = obtenidas.difference(esperadas).collect();
            let faltan: Vec<_> = esperadas.difference(&obtenidas).collect();
            fallos.push(format!(
                "{consulta:?}: sobran {sobran:?}, faltan {faltan:?}"
            ));
        }
    }
    assert!(fallos.is_empty(), "\n{}", fallos.join("\n"));
    assert!(fijo().esperado.exacto.len() >= 38);
}

#[test]
fn guion_inicial_y_mayusculas_dan_igual() {
    assert_eq!(paginas("-KM3"), paginas("KM3"));
    assert_eq!(paginas("-km3"), *esperado("KM3"));
    assert_eq!(paginas("x1:15"), *esperado("X1:15"));
    assert_eq!(paginas("%q1.2"), *esperado("%Q1.2"));
    assert_eq!(paginas("-KM3:A1"), *esperado("KM3:A1"));
}

/// Las parecidas existen solas en alguna página y no se cuelan.
#[test]
fn parecidas_no_se_confunden() {
    for (buscada, parecida) in [
        ("KM3", "KM30"),
        ("X1:15", "X1:150"),
        ("X1:15", "X1:1"),
        ("Y12", "Y120"),
        ("Y12", "Y1"),
        ("Q1.2", "Q1.20"),
        ("Q1.2", "Q12"),
        ("=A1+P2-KM3", "=A1+P2-KM30"),
        ("KM3:A1", "KM30:A1"),
    ] {
        let solo_parecida: BTreeSet<_> = esperado(parecida).difference(esperado(buscada)).collect();
        assert!(
            !solo_parecida.is_empty(),
            "el PDF no prueba {buscada} vs {parecida}"
        );
        let obtenidas = paginas(buscada);
        for p in solo_parecida {
            assert!(
                !obtenidas.contains(p),
                "{buscada} devolvió {p:?}, que solo tiene {parecida}"
            );
        }
    }
}

#[test]
fn borne_da_aparato_pero_nunca_el_numero_suelto() {
    // X1:15 y -KM3:A1 se encuentran por su aparato...
    assert!(esperado("X1").is_superset(esperado("X1:15")));
    assert!(paginas("X1").is_superset(&paginas("X1:15")));
    assert!(paginas("KM3").is_superset(&paginas("KM3:A1")));
    // ...pero "15" no encuentra páginas cuyo único 15 es el de X1:15.
    let solo_borne: BTreeSet<_> = esperado("X1:15").difference(esperado("15")).collect();
    assert!(!solo_borne.is_empty());
    let quince = paginas("15");
    assert!(solo_borne.iter().all(|p| !quince.contains(*p)));
    // ni "A1" las de -KM3:A1
    let a1 = paginas("A1");
    assert!(esperado("KM3:A1").iter().all(|p| !a1.contains(p)));
}

#[test]
fn designacion_completa_por_aparato_y_entera() {
    let entera = paginas("=A1+P2-KM3");
    assert!(!entera.is_empty());
    assert!(paginas("KM3").is_superset(&entera));
    assert_eq!(paginas("+P2-KM3"), *esperado("+P2-KM3"));
}

#[test]
fn plc_con_y_sin_porcentaje() {
    let con = paginas("%Q1.2");
    let sin = paginas("Q1.2");
    assert!(!con.is_empty());
    assert!(sin.is_superset(&con), "Q1.2 debe encontrar %Q1.2");
    assert!(sin.len() > con.len(), "Q1.2 también es un interruptor");
    assert_eq!(paginas("I0.0"), paginas("%I0.0"));
}

#[test]
fn referencias_unicas_en_una_sola_pagina() {
    for unica in [
        "KA97",
        "Y88",
        "S4.7",
        "%M12.3",
        "M12.3",
        "=B2+P9-KM7",
        "KM7",
        "X9:42",
        "dégrippant",
        "muñón",
    ] {
        let r = buscar(unica);
        assert_eq!(
            r.len(),
            1,
            "{unica}: {:?}",
            r.iter().map(clave).collect::<Vec<_>>()
        );
        assert_eq!(esperado(unica).len(), 1);
        assert_eq!(clave(&r[0]), *esperado(unica).first().unwrap());
    }
}

#[test]
fn sin_acentos_ni_mayusculas() {
    let ev = esperado("electrovalvula");
    for q in ["electroválvula", "ELECTROVALVULA", "Electroválvula"] {
        assert_eq!(paginas(q), *ev, "{q}");
    }
    assert_eq!(paginas("Électrovanne"), *esperado("electrovanne"));
    assert_eq!(paginas("degrippant"), paginas("DÉGRIPPANT"));
    assert_eq!(paginas("munon"), paginas("muñón"));
}

/// "prensa 15" pone primero todas las páginas de la prensa 15 y ninguna de la 5.
#[test]
fn nombre_de_maquina_primero() {
    for maquina in ["prensa 15", "prensa 5"] {
        let esperadas = &fijo().esperado.primeros[maquina];
        let r = buscar(maquina);
        let primeras: BTreeSet<Clave> = r.iter().take(esperadas.len()).map(clave).collect();
        assert_eq!(&primeras, esperadas, "{maquina}");
    }
    // La carpeta prensa-15 se encuentra por su nombre
    assert!(paginas("prensa 15").contains(&("prensa-15".into(), "hidraulico.pdf".into(), 2)));
    assert!(paginas("prensa-15").contains(&("prensa-15".into(), "hidraulico.pdf".into(), 2)));
    // y la prensa 5 nunca aparece entre las de la 15
    let p15 = &fijo().esperado.primeros["prensa 15"];
    let p5 = &fijo().esperado.primeros["prensa 5"];
    assert!(p15.is_disjoint(p5));
}

#[test]
fn sin_sintaxis_de_tantivy() {
    // Ni exclusión, ni campo, ni operadores
    assert!(!paginas("-KM3").is_empty());
    assert!(paginas("texto:Y12").is_empty());
    assert!(paginas("maquina:prensa").is_empty());
    assert_eq!(paginas("KM3 AND Y12"), BTreeSet::new());
    assert!(search::buscar(&fijo().indice, " - : ", 10).is_err());
}

#[test]
fn resultado_con_fragmento_resaltado() {
    let r = &buscar("X1:15")[0];
    let resaltado: Vec<&str> = r
        .fragmento
        .iter()
        .filter(|t| t.resaltado)
        .map(|t| t.texto.as_str())
        .collect();
    assert!(!resaltado.is_empty());
    assert!(resaltado.iter().all(|t| *t == "X1:15"), "{resaltado:?}");
    // Coincidencia solo por nombre de carpeta: fragmento = principio de la página
    let r = buscar("prensa 15");
    let carpeta = r
        .iter()
        .find(|r| r.maquina == "prensa-15" && r.archivo == "electrico.pdf" && r.pagina == 2)
        .unwrap();
    assert!(carpeta.fragmento.iter().any(|t| t.texto.contains("Hoja 2")));
}

#[test]
fn indice_inexistente_da_error_claro() {
    let tmp = tempfile::tempdir().unwrap();
    let e = search::buscar(&tmp.path().join("nada"), "KM3", 10).unwrap_err();
    assert!(format!("{e:#}").contains("archivman index"));
}
