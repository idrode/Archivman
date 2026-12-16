//! Tests de indexado y búsqueda contra los PDFs inventados de tests/fixtures.
//! La lista de qué hay en cada página la genera tests/fixtures/generar.py
//! en tests/fixtures/esperado.tsv.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archivman::index::{self, Informe, Pagina};
use archivman::search::{self, Busqueda, Opciones, Resultado};
use archivman::sinonimos::Sinonimos;
use archivman::tipos::Tipo;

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

/// Solo páginas de PDF (sin las notas de las fichas), sin sinónimos ni erratas.
fn buscar(consulta: &str) -> Vec<Resultado> {
    let mut r = search::buscar(&fijo().indice, consulta, 10_000).unwrap();
    r.retain(|r| !r.nota);
    r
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
    assert_eq!(f.informe.pdfs, 7);
    assert_eq!(f.informe.paginas, 221);
    // Sin OCR no se lee ninguna escaneada
    assert!(f.informe.ocr.is_empty());
    // plegadora12: 10 hojas con cajetín, 5 de ellas listas
    assert_eq!(f.informe.con_titulo, 10);
    assert_eq!(f.informe.listas, 5);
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
    assert_eq!(listadas.len(), 8);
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
    for maquina in ["prensa 15", "prensa 5", "plegadora 12"] {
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

/// Da igual escribir la máquina junta, separada o con guion, tenga o no
/// guion la carpeta.
#[test]
fn nombre_de_maquina_junto_o_separado() {
    let p15 = paginas("prensa 15");
    let carpeta_p15: BTreeSet<Clave> = p15.iter().filter(|c| c.0 == "prensa-15").cloned().collect();
    assert_eq!(carpeta_p15.len(), 5);
    assert!(paginas("prensa15").is_superset(&carpeta_p15));
    let p12 = paginas("plegadora 12");
    assert_eq!(p12.len(), 10);
    assert_eq!(paginas("plegadora12"), p12);
    assert_eq!(paginas("plegadora-12"), p12);
    assert_eq!(paginas("Plegadora 12"), p12);
}

fn en(maquina: &str, consulta: &str) -> Vec<Resultado> {
    let carpeta = search::resolver_maquina(&fijo().indice, maquina).unwrap();
    let mut r = search::buscar_en(&fijo().indice, consulta, Some(&carpeta), 10_000).unwrap();
    r.retain(|r| !r.nota);
    r
}

#[test]
fn lista_y_eleccion_de_maquinas() {
    let ix = &fijo().indice;
    assert_eq!(
        search::maquinas(ix).unwrap(),
        [
            "escaneos",
            "nave-norte",
            "plegadora12",
            "prensa-15",
            "prensa-5",
            "presse-07"
        ]
    );
    for (escrita, carpeta) in [
        ("prensa 15", "prensa-15"),
        ("PRENSA15", "prensa-15"),
        ("prensa-5", "prensa-5"),
        ("plegadora 12", "plegadora12"),
        ("Presse 07", "presse-07"),
    ] {
        assert_eq!(search::resolver_maquina(ix, escrita).unwrap(), carpeta);
    }
    let e = format!("{:#}", search::resolver_maquina(ix, "prensa").unwrap_err());
    assert!(e.contains("prensa-15") && e.contains("plegadora12"), "{e}");
    assert!(search::resolver_maquina(ix, "prensa 1").is_err());
}

/// Con máquina elegida solo salen sus páginas, y todas las que tocan.
#[test]
fn filtro_por_maquina() {
    for (maquina, carpeta) in [("prensa 15", "prensa-15"), ("presse07", "presse-07")] {
        for q in ["KM3", "Y12", "Q1.2", "electrovalvula"] {
            let obtenidas: BTreeSet<Clave> = en(maquina, q).iter().map(clave).collect();
            let esperadas: BTreeSet<Clave> = esperado(q)
                .iter()
                .filter(|c| c.0 == carpeta)
                .cloned()
                .collect();
            assert_eq!(obtenidas, esperadas, "{q} en {maquina}");
        }
    }
    // KM3 sale en nave-norte y prensa-5, pero no si se elige prensa 15
    assert!(paginas("KM3").iter().any(|c| c.0 == "nave-norte"));
    assert!(
        en("prensa 15", "KM3")
            .iter()
            .all(|r| r.maquina == "prensa-15")
    );
    // Nada de la máquina: sin resultados, no error
    assert!(en("plegadora 12", "KM3").is_empty());
}

fn primera(maquina: &str, consulta: &str) -> (u64, Option<String>) {
    let r = &en(maquina, consulta)[0];
    (r.pagina, r.titulo.clone())
}

/// La hoja de esquema sale antes que las listas que repiten la referencia.
#[test]
fn esquema_antes_que_listas() {
    let r = buscar("KM8");
    let orden: Vec<u64> = r.iter().map(|r| r.pagina).collect();
    assert_eq!(orden.len(), 5, "{orden:?}");
    assert_eq!(orden[0], 2, "{orden:?}");
    assert_eq!(r[0].titulo.as_deref(), Some("Motors"));
    // Las listas siguen saliendo, detrás
    let titulos: BTreeSet<_> = r.iter().filter_map(|r| r.titulo.clone()).collect();
    for t in ["Interconnect diagram", "Cable Overview", "Lista de bornes"] {
        assert!(titulos.contains(t), "{titulos:?}");
    }
}

/// El título de la hoja pesa más que el texto suelto.
#[test]
fn titulo_de_hoja_primero() {
    assert_eq!(
        primera("plegadora12", "pump"),
        (3, Some("Hydraulic Pump Unit".into()))
    );
    assert_eq!(
        primera("plegadora12", "hydraulic pump"),
        (3, Some("Hydraulic Pump Unit".into()))
    );
    assert_eq!(primera("plegadora12", "motors").0, 2);
    assert_eq!(primera("plegadora12", "plc diagram").0, 4);
    assert_eq!(
        primera("plegadora12", "butt end"),
        (10, Some("Butt-end Detached".into()))
    );
    // Sin cajetín no hay título
    assert!(buscar("KA97")[0].titulo.is_none());
}

/// Direcciones de Allen-Bradley: enteras y por sus prefijos.
#[test]
fn direcciones_allen_bradley() {
    let tarjeta = BTreeSet::from([("plegadora12".to_string(), "esquema.pdf".to_string(), 4)]);
    for q in ["I:13.1/11", "i:13.1", "I:13", "I:13.10/2", "I:13.10"] {
        assert_eq!(paginas(q), tarjeta, "{q}");
    }
    assert!(paginas("I:13.1/1").is_empty());
    assert!(paginas("13.1/11").is_empty());
}

/// Mientras se escribe una dirección, cada paso encuentra algo y nunca
/// desaparece la buena: `i:` -> `i:2` -> `i:2.1` -> `i:2.1/a` -> `i:2.1/a+`.
#[test]
fn direccion_de_plc_paso_a_paso() {
    let analogica = ("plegadora12".to_string(), "esquema.pdf".to_string(), 5);
    for q in ["i:", "I:", "i:2", "i:2.1", "i:2.1/a", "I:2.1/A+"] {
        let r = paginas(q);
        assert!(r.contains(&analogica), "{q}: {r:?}");
    }
    // i: encuentra todas las hojas con entradas I:
    assert_eq!(paginas("i:"), *esperado("I:"));
    assert_eq!(paginas("I:2"), *esperado("I:2"));
    // I:2 no se confunde con I:20 (que está sola en la hoja 4), ni al revés
    let plc = ("plegadora12".to_string(), "esquema.pdf".to_string(), 4);
    assert!(esperado("I:20").contains(&plc));
    assert!(!paginas("I:2").contains(&plc));
    assert!(!paginas("I:20").contains(&analogica));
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

// --- Tipo de cada PDF --------------------------------------------------------

fn tipo_de(maquina: &str, archivo: &str) -> (Option<Tipo>, String) {
    let t = fijo()
        .informe
        .tipos
        .iter()
        .find(|t| t.maquina == maquina && t.archivo == archivo)
        .unwrap_or_else(|| panic!("sin tipo apuntado para {maquina}/{archivo}"));
    (t.tipo, t.motivo.clone())
}

/// Ficha, luego nombre, luego contenido; el informe dice por qué.
#[test]
fn tipo_por_ficha_nombre_o_contenido() {
    assert_eq!(fijo().informe.tipos.len(), 7);
    let e = Some(Tipo::Electrico);
    assert_eq!(tipo_de("prensa-15", "electrico.pdf"), (e, "nombre".into()));
    assert_eq!(
        tipo_de("prensa-15", "hidraulico.pdf"),
        (Some(Tipo::Hidraulico), "nombre".into())
    );
    assert_eq!(tipo_de("prensa-5", "electrico.pdf"), (e, "nombre".into()));
    // La ficha de presse-07 dice «Tipo schema.pdf: électrique»
    assert_eq!(tipo_de("presse-07", "schema.pdf"), (e, "ficha".into()));
    // nave-norte mezcla hojas eléctricas e hidráulicas en un solo PDF
    assert_eq!(
        tipo_de("nave-norte", "esquemas-nave.pdf"),
        (None, "el contenido no lo deja claro".into())
    );
    let (t, motivo) = tipo_de("plegadora12", "esquema.pdf");
    assert_eq!(t, e, "{motivo}");
    assert!(motivo.starts_with("contenido"), "{motivo}");
    assert_eq!(
        tipo_de("escaneos", "fotocopia.pdf"),
        (None, "sin texto".into())
    );
    assert!(
        fijo().informe.avisos.is_empty(),
        "{:?}",
        fijo().informe.avisos
    );
}

fn con(consulta: &str, op: Opciones) -> Busqueda {
    search::buscar_con(&fijo().indice, consulta, &op).unwrap()
}

fn opciones(sinonimos: &Sinonimos) -> Opciones<'_> {
    Opciones {
        maquina: None,
        dentro: None,
        tipo: None,
        sinonimos,
        erratas: false,
        parciales: false,
        limite: 10_000,
    }
}

#[test]
fn filtro_por_tipo() {
    let ninguno = Sinonimos::ninguno();
    let hidraulico = con(
        "Y12",
        Opciones {
            tipo: Some(Tipo::Hidraulico),
            ..opciones(&ninguno)
        },
    );
    let paginas: BTreeSet<Clave> = hidraulico
        .resultados
        .iter()
        .filter(|r| !r.nota)
        .map(clave)
        .collect();
    assert_eq!(
        paginas,
        BTreeSet::from([("prensa-15".into(), "hidraulico.pdf".into(), 2)])
    );
    assert!(
        hidraulico
            .resultados
            .iter()
            .all(|r| r.nota || r.tipo == Some("hidráulico"))
    );
    // Eléctrico: todas menos la hidráulica y las de nave-norte (sin tipo)
    let electrico = con(
        "Y12",
        Opciones {
            tipo: Some(Tipo::Electrico),
            ..opciones(&ninguno)
        },
    );
    let paginas: BTreeSet<Clave> = electrico
        .resultados
        .iter()
        .filter(|r| !r.nota)
        .map(clave)
        .collect();
    let mut todas = esperado("Y12").clone();
    todas.retain(|c| c.0 != "nave-norte");
    todas.remove(&("prensa-15".into(), "hidraulico.pdf".into(), 2));
    assert_eq!(paginas.len(), 2);
    assert_eq!(paginas, todas);
    // Etiqueta en el resultado; sin tipo, nada
    let r = en("prensa 15", "Y12");
    let tipos: BTreeSet<_> = r.iter().map(|r| (r.archivo.as_str(), r.tipo)).collect();
    assert_eq!(
        tipos,
        BTreeSet::from([
            ("electrico.pdf", Some("eléctrico")),
            ("hidraulico.pdf", Some("hidráulico"))
        ])
    );
    assert_eq!(buscar("KA97")[0].tipo, None);
    assert_eq!(
        search::tipos(&fijo().indice).unwrap(),
        [Tipo::Electrico, Tipo::Hidraulico]
    );
    assert_eq!(
        search::resolver_tipo("hydraulique").unwrap(),
        Tipo::Hidraulico
    );
    assert!(search::resolver_tipo("plano").is_err());
}

// --- Fichas ------------------------------------------------------------------

#[test]
fn ficha_alias_para_elegir_y_buscar_la_maquina() {
    let ix = &fijo().indice;
    for (escrita, carpeta) in [
        ("P15", "prensa-15"),
        ("prensa quince", "prensa-15"),
        ("presse sept", "presse-07"),
    ] {
        assert_eq!(search::resolver_maquina(ix, escrita).unwrap(), carpeta);
    }
    let maquinas = search::maquinas_con_alias(ix).unwrap();
    let p15 = maquinas.iter().find(|m| m.carpeta == "prensa-15").unwrap();
    assert_eq!(p15.alias, ["prensa quince", "P15", "presse 15"]);
    assert!(
        maquinas
            .iter()
            .find(|m| m.carpeta == "prensa-5")
            .unwrap()
            .alias
            .is_empty()
    );
    // Buscar por el alias encuentra las páginas de la máquina
    let por_alias = paginas("P15");
    assert_eq!(por_alias.len(), 5, "{por_alias:?}");
    assert!(por_alias.iter().all(|c| c.0 == "prensa-15"));
    assert!(paginas("prensa quince").iter().all(|c| c.0 == "prensa-15"));
}

/// Cada punto de la lista de averías es un resultado, y va antes que las
/// páginas si lo buscado está en él.
#[test]
fn notas_de_la_ficha_primero() {
    let r = search::buscar(&fijo().indice, "KM3", 10_000).unwrap();
    assert!(r[0].nota, "{:?}", r[0]);
    assert_eq!(
        (r[0].maquina.as_str(), r[0].archivo.as_str(), r[0].pagina),
        ("prensa-15", "ficha.md", 1)
    );
    assert_eq!(r[0].titulo.as_deref(), Some("Averías conocidas"));
    assert!(
        r[0].fragmento
            .iter()
            .any(|t| t.resaltado && t.texto == "-KM3")
    );
    assert!(r[1..].iter().all(|r| !r.nota));
    // Y12 sale en las dos fichas
    let notas: BTreeSet<_> = search::buscar(&fijo().indice, "Y12", 10_000)
        .unwrap()
        .into_iter()
        .take_while(|r| r.nota)
        .map(|r| r.maquina)
        .collect();
    assert_eq!(
        notas,
        BTreeSet::from(["prensa-15".into(), "presse-07".into()])
    );
    // Solo por el nombre de la máquina, la nota no sale
    let r = search::buscar(&fijo().indice, "prensa 15", 10_000).unwrap();
    assert!(r.iter().all(|r| !r.nota));
    // Con máquina elegida, solo sus notas
    let r = search::buscar_en(&fijo().indice, "Y12", Some("presse-07"), 10_000).unwrap();
    assert!(r[0].nota && r[0].maquina == "presse-07");
    assert!(r.iter().all(|r| r.maquina == "presse-07"));
    assert_eq!(fijo().informe.fichas.len(), 2);
}

#[test]
fn ficha_con_tipo_de_un_pdf_que_no_existe_avisa() {
    let tmp = tempfile::tempdir().unwrap();
    let maquina = tmp.path().join("datos/torno-1");
    std::fs::create_dir_all(&maquina).unwrap();
    std::fs::copy(
        fixtures().join("data/prensa-15/hidraulico.pdf"),
        maquina.join("planos.pdf"),
    )
    .unwrap();
    std::fs::write(
        maquina.join("ficha.md"),
        "Tipo planos.pdf: mecánico\nTipo otro.pdf: eléctrico\n",
    )
    .unwrap();
    let informe = index::indexar(&tmp.path().join("datos"), &tmp.path().join("indice")).unwrap();
    assert_eq!(informe.avisos.len(), 2, "{:?}", informe.avisos);
    assert!(informe.avisos.iter().any(|a| a.contains("otro.pdf")));
    assert!(informe.avisos.iter().any(|a| a.contains("mecánico")));
    // Tipo de la ficha que no se entiende: se decide por el contenido
    assert_eq!(informe.tipos[0].tipo, Some(Tipo::Hidraulico));
}

// --- Sinónimos ---------------------------------------------------------------

#[test]
fn sinonimos_encuentran_la_otra_lengua() {
    let s = Sinonimos::leer("bomba, pump, pompe\nprensa, presse").unwrap();
    let b = con(
        "bomba",
        Opciones {
            maquina: Some("plegadora12"),
            ..opciones(&s)
        },
    );
    let r: Vec<_> = b.resultados.iter().filter(|r| !r.nota).collect();
    // «pump» está en las hojas 3 y 4 de la plegadora, y en el índice (hoja 1)
    assert_eq!(
        r.iter().map(|r| r.pagina).collect::<BTreeSet<_>>(),
        BTreeSet::from([1, 3, 4])
    );
    // Se resalta lo que se encontró de verdad
    assert!(r.iter().all(|r| r.equivalentes == ["pump"]), "{r:?}");
    assert!(
        r[0].fragmento
            .iter()
            .any(|t| t.resaltado && t.texto.eq_ignore_ascii_case("pump"))
    );
    assert!(b.correcciones.is_empty());
    // Sin sinónimos, nada
    assert!(en("plegadora12", "bomba").is_empty());
    // «prensa» encuentra también la carpeta presse-07
    let b = con("prensa", opciones(&s));
    assert!(b.resultados.iter().any(|r| r.maquina == "presse-07"));
}

#[test]
fn sinonimos_nunca_en_referencias() {
    // Aunque estén en el archivo, no se aceptan
    assert!(Sinonimos::leer("km3, contactor").is_err());
    // Y las referencias de la consulta no buscan sinónimos
    let s = Sinonimos::por_defecto();
    let b = con("Y12", opciones(&s));
    assert!(b.resultados.iter().all(|r| r.equivalentes.is_empty()));
}

// --- Erratas -----------------------------------------------------------------

#[test]
fn erratas_en_palabras_que_no_salen_en_ningun_plano() {
    let s = Sinonimos::ninguno();
    let erratas = |q| {
        con(
            q,
            Opciones {
                erratas: true,
                ..opciones(&s)
            },
        )
    };
    // 1 error en 5-7 letras
    let b = erratas("cilimdro");
    assert_eq!(b.correcciones.len(), 1);
    assert_eq!(b.correcciones[0].escrita, "cilimdro");
    assert_eq!(b.correcciones[0].buscada, "cilindro");
    assert!(!b.resultados.is_empty());
    assert!(b.resultados.iter().all(|r| r.equivalentes == ["cilindro"]));
    // 2 errores en 8 o más
    let b = erratas("electrovalbla");
    assert_eq!(b.correcciones[0].buscada, "electrovalvula");
    let correcta: BTreeSet<Clave> = buscar("electrovalvula").iter().map(clave).collect();
    let corregida: BTreeSet<Clave> = b.resultados.iter().filter(|r| !r.nota).map(clave).collect();
    assert_eq!(corregida, correcta);
    assert_eq!(
        search::aviso_correcciones(&b.correcciones).unwrap(),
        "Sin «electrovalbla»; resultados para «electrovalvula»."
    );
    // Nunca en referencias, ni palabras cortas, ni palabras que existen
    for q in ["KM33", "Y13", "X1:16", "pmup", "contactor"] {
        assert!(erratas(q).correcciones.is_empty(), "{q}");
    }
    assert!(erratas("KM33").resultados.is_empty());
    // Sin erratas activadas, nada
    assert!(con("cilimdro", opciones(&s)).resultados.is_empty());
}
