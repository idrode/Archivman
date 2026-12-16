//! Documentos de funcionamiento (`<máquina>/lectura/`) contra los PDFs
//! inventados de tests/fixtures/lectura (los genera tests/fixtures/generar.py).
//! Solo se encuentran por los elementos (`Y12`, `-KA1`), como mucho 3 por
//! búsqueda, detrás de las notas y delante de los esquemas.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archivman::index::{self, Informe, LecturaPdf};
use archivman::search::{self, DocLectura, MAX_LECTURA, Resultado};
use archivman::sinonimos::Sinonimos;
use archivman::web;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

fn datos() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lectura")
}

struct Fijo {
    _tmp: tempfile::TempDir,
    indice: PathBuf,
    informe: Informe,
}

fn fijo() -> &'static Fijo {
    static FIJO: OnceLock<Fijo> = OnceLock::new();
    FIJO.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let indice = tmp.path().join("indice");
        let informe = index::indexar(&datos(), &indice).expect("indexar fixtures de lectura");
        Fijo {
            _tmp: tmp,
            indice,
            informe,
        }
    })
}

fn buscar_en(consulta: &str, maquina: Option<&str>) -> Vec<Resultado> {
    search::buscar_en(&fijo().indice, consulta, maquina, 100).unwrap()
}

/// (máquina, archivo, página) de las tarjetas de funcionamiento.
fn lectura(consulta: &str) -> BTreeSet<(String, String, u64)> {
    buscar_en(consulta, None)
        .into_iter()
        .filter(|r| r.lectura)
        .map(|r| (r.maquina, r.archivo, r.pagina))
        .collect()
}

fn clave(m: &str, a: &str, p: u64) -> (String, String, u64) {
    (m.into(), a.into(), p)
}

#[test]
fn el_informe_lista_los_documentos_de_funcionamiento() {
    let f = fijo();
    assert_eq!(
        f.informe.lectura,
        [
            LecturaPdf {
                maquina: "prensa-15".into(),
                archivo: "lectura/funcionamiento.pdf".into(),
                paginas: 3
            },
            LecturaPdf {
                maquina: "prensa-15".into(),
                archivo: "lectura/seguridades.pdf".into(),
                paginas: 1
            },
            LecturaPdf {
                maquina: "prensa-5".into(),
                archivo: "Lectura/manual.pdf".into(),
                paginas: 1
            },
        ]
    );
    assert_eq!(f.informe.pdfs, 5);
    assert_eq!(f.informe.paginas, 8);
    // No son esquemas: sin tipo ni referencias cruzadas
    assert!(
        f.informe
            .tipos
            .iter()
            .all(|t| !index::es_lectura(&t.archivo))
    );
    assert!(
        f.informe
            .cruzadas
            .iter()
            .all(|c| !index::es_lectura(&c.archivo))
    );
    assert!(f.informe.errores.is_empty(), "{:?}", f.informe.errores);
}

#[test]
fn un_elemento_da_su_funcionamiento_antes_que_los_esquemas() {
    let r = buscar_en("Y12", None);
    let n = r.iter().filter(|r| r.lectura).count();
    assert_eq!(n, MAX_LECTURA, "{r:?}");
    // Primero las tarjetas de funcionamiento, luego las páginas
    assert!(r[..n].iter().all(|r| r.lectura));
    let esquemas: BTreeSet<_> = r[n..]
        .iter()
        .map(|r| (r.maquina.clone(), r.archivo.clone(), r.pagina))
        .collect();
    assert_eq!(
        esquemas,
        BTreeSet::from([
            clave("prensa-15", "electrico.pdf", 1),
            clave("prensa-5", "electrico.pdf", 1),
        ])
    );
    // El fragmento resalta el elemento
    let t = &r[0];
    assert!(
        t.fragmento.iter().any(|t| t.resaltado && t.texto == "Y12"),
        "{:?}",
        t.fragmento
    );
    assert_eq!(t.tipo, None);
    assert!(t.saltos.is_empty());
}

#[test]
fn elementos_con_guion_y_sin_mayusculas() {
    let esperadas = BTreeSet::from([clave("prensa-15", "lectura/seguridades.pdf", 1)]);
    assert_eq!(lectura("-KA1"), esperadas);
    assert_eq!(lectura("ka1"), esperadas);
    assert_eq!(
        lectura("S1"),
        BTreeSet::from([clave("prensa-15", "lectura/funcionamiento.pdf", 1)])
    );
    // Todos los elementos tienen que estar en la página
    assert_eq!(lectura("Y12 Y13"), esperadas);
}

#[test]
fn palabras_y_numeros_sueltos_no_dan_funcionamiento() {
    for consulta in [
        "presion",
        "presión",
        "bomba",
        "cilindro",
        "15",
        "funcionamiento",
        "prensa 15",
    ] {
        assert!(lectura(consulta).is_empty(), "{consulta}");
    }
    // Los esquemas se siguen encontrando por palabras
    assert!(!buscar_en("contactor", None).is_empty());
}

#[test]
fn la_maquina_filtra_y_las_demas_palabras_se_ignoran() {
    let de_15 = BTreeSet::from([
        clave("prensa-15", "lectura/funcionamiento.pdf", 1),
        clave("prensa-15", "lectura/seguridades.pdf", 1),
    ]);
    // Escrita en la consulta
    assert_eq!(lectura("prensa 15 Y12"), de_15);
    assert_eq!(lectura("prensa-15 Y12"), de_15);
    // Elegida en el selector
    let r: BTreeSet<_> = buscar_en("Y12", Some("prensa-5"))
        .into_iter()
        .filter(|r| r.lectura)
        .map(|r| (r.maquina, r.archivo, r.pagina))
        .collect();
    assert_eq!(
        r,
        BTreeSet::from([clave("prensa-5", "Lectura/manual.pdf", 1)])
    );
    // Una palabra que no es una máquina no quita el funcionamiento
    assert_eq!(lectura("Y13 bobina"), lectura("Y13"));
    assert_eq!(lectura("Y13").len(), 2);
}

#[test]
fn las_notas_y_el_limite_van_primero() {
    // Con límite 1 solo cabe una tarjeta
    let r = search::buscar(&fijo().indice, "Y12", 1).unwrap();
    assert_eq!(r.len(), 1);
    assert!(r[0].lectura);
}

#[test]
fn la_cabecera_de_terminal_lo_marca() {
    let r = buscar_en("S1", None);
    assert_eq!(
        search::cabecera(&r[0]),
        "prensa-15 · lectura/funcionamiento.pdf · pág. 1 [funcionamiento]"
    );
}

#[test]
fn documentos_por_maquina() {
    let ind = &fijo().indice;
    assert_eq!(
        search::documentos_lectura(ind, "prensa-15").unwrap(),
        [
            DocLectura {
                archivo: "lectura/funcionamiento.pdf".into(),
                paginas: 3
            },
            DocLectura {
                archivo: "lectura/seguridades.pdf".into(),
                paginas: 1
            },
        ]
    );
    let maquinas = search::maquinas_con_alias(ind).unwrap();
    let n: Vec<_> = maquinas
        .iter()
        .map(|m| (m.carpeta.as_str(), m.lectura))
        .collect();
    assert_eq!(n, [("prensa-15", 2), ("prensa-5", 1)]);
}

// --- Web ---

async fn pedir(uri: &str) -> (StatusCode, String, Vec<u8>) {
    let estado = web::Estado::new(&datos(), &fijo().indice)
        .unwrap()
        .con_ocr(None)
        .con_sinonimos(Sinonimos::por_defecto());
    let req = Request::builder()
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8080")
        .body(Body::empty())
        .unwrap();
    let resp = web::router(estado).oneshot(req).await.unwrap();
    let st = resp.status();
    let tipo = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap().to_string())
        .unwrap_or_default();
    let cuerpo = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (st, tipo, cuerpo)
}

fn json(cuerpo: &[u8]) -> serde_json::Value {
    serde_json::from_slice(cuerpo).unwrap()
}

#[tokio::test]
async fn api_lista_los_documentos_de_una_maquina() {
    let (st, _, c) = pedir("/api/lectura?maquina=prensa-15").await;
    assert_eq!(st, StatusCode::OK);
    let v = json(&c);
    assert_eq!(v["maquina"], "prensa-15");
    let archivos: Vec<_> = v["documentos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["archivo"].as_str().unwrap(),
                d["paginas"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        archivos,
        [
            ("lectura/funcionamiento.pdf", 3),
            ("lectura/seguridades.pdf", 1)
        ]
    );
    // Cada uno se puede abrir
    let (st, tipo, _) = pedir("/pdf/prensa-15/lectura/funcionamiento.pdf").await;
    assert_eq!(st, StatusCode::OK);
    assert!(tipo.contains("pdf"), "{tipo}");
}

#[tokio::test]
async fn api_lectura_solo_maquinas_del_indice() {
    for m in ["no-existe", "..", "../lectura", "prensa-15/..", ""] {
        let uri = format!("/api/lectura?maquina={}", urlencoding(m));
        let (st, _, _) = pedir(&uri).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{m}");
    }
}

/// Codifica lo justo para la consulta de los tests.
fn urlencoding(s: &str) -> String {
    s.replace('/', "%2F").replace('.', "%2E")
}

#[tokio::test]
async fn pagina_de_funcionamiento_y_maquinas() {
    let (st, tipo, c) = pedir("/lectura/prensa-15").await;
    assert_eq!(st, StatusCode::OK);
    assert!(tipo.starts_with("text/html"), "{tipo}");
    assert!(String::from_utf8_lossy(&c).contains("/static/lectura.js"));
    let (st, _, _) = pedir("/static/lectura.js").await;
    assert_eq!(st, StatusCode::OK);

    let (_, _, c) = pedir("/api/maquinas").await;
    let v = json(&c);
    let m: Vec<_> = v["maquinas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["carpeta"].as_str().unwrap(),
                m["lectura"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(m, [("prensa-15", 2), ("prensa-5", 1)]);
}

#[tokio::test]
async fn api_buscar_marca_las_tarjetas() {
    let (st, _, c) = pedir("/api/buscar?q=-KA1").await;
    assert_eq!(st, StatusCode::OK);
    let v = json(&c);
    let r = v["resultados"].as_array().unwrap();
    assert_eq!(r[0]["lectura"], true);
    assert_eq!(r[0]["archivo"], "lectura/seguridades.pdf");
    assert_eq!(r[1]["lectura"], false);
    assert_eq!(r[1]["archivo"], "electrico.pdf");
}
