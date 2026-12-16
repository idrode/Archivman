//! Subcarpetas dentro de una máquina, a cualquier nivel, contra los PDFs
//! inventados de tests/fixtures/carpetas (los genera
//! tests/fixtures/generar.py): `prensa-15/puller/variadores/altivar.pdf`...

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archivman::index::{self, Informe};
use archivman::search::{self, Busqueda, Opciones, Subcarpeta};
use archivman::sinonimos::Sinonimos;
use archivman::tipos::Tipo;
use archivman::web;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

const VARIADOR: &str = "prensa-15/puller/variadores/altivar.pdf";

fn datos() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/carpetas")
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
        let informe = index::indexar(&datos(), &indice).expect("indexar fixtures de carpetas");
        Fijo {
            _tmp: tmp,
            indice,
            informe,
        }
    })
}

fn buscar(consulta: &str, dentro: Option<&str>, tipo: Option<Tipo>) -> Busqueda {
    let sinonimos = Sinonimos::por_defecto();
    let op = Opciones {
        maquina: None,
        dentro,
        tipo,
        sinonimos: &sinonimos,
        erratas: true,
        parciales: true,
        limite: 100,
    };
    search::buscar_con(&fijo().indice, consulta, &op).unwrap()
}

/// `máquina/archivo#página` de cada resultado, en orden.
fn claves(b: &Busqueda) -> Vec<String> {
    b.resultados
        .iter()
        .map(|r| format!("{}/{}#{}", r.maquina, r.archivo, r.pagina))
        .collect()
}

fn ordenadas(b: &Busqueda) -> Vec<String> {
    let mut c = claves(b);
    c.sort();
    c
}

#[test]
fn el_nombre_de_la_subcarpeta_se_busca() {
    // Ninguna hoja dice «puller»: sale por la carpeta, en las dos máquinas
    assert_eq!(
        ordenadas(&buscar("puller Y12", None, None)),
        [
            "prensa-15/puller/electrico.pdf#1",
            "prensa-15/puller/lectura/ciclo.pdf#1",
            "prensa-15/puller/variadores/altivar.pdf#2",
            "prensa-5/puller/electrico.pdf#1",
        ]
    );
    assert_eq!(
        ordenadas(&buscar("prensa 5 puller Y12", None, None)),
        ["prensa-5/puller/electrico.pdf#1"]
    );
    // Y con erratas
    let b = buscar("estirdora", None, None);
    assert_eq!(b.correcciones[0].buscada, "estiradora");
    assert_eq!(b.resultados.len(), 2);
    // lectura/ no es una parte de la máquina
    assert!(claves(&buscar("lectura", None, None)).is_empty());
}

#[test]
fn dentro_de_una_carpeta_con_sus_subcarpetas() {
    assert_eq!(
        ordenadas(&buscar("Y12", Some("prensa-15/puller"), None)),
        [
            "prensa-15/puller/electrico.pdf#1",
            "prensa-15/puller/lectura/ciclo.pdf#1",
            "prensa-15/puller/variadores/altivar.pdf#2",
        ]
    );
    // La nota de la ficha es de la máquina entera
    let maquina = claves(&buscar("Y12", Some("prensa-15"), None));
    assert_eq!(maquina[0], "prensa-15/ficha.md#1");
    assert_eq!(maquina.len(), 6);
    // No basta el nombre de la carpeta, que ya lo llevan todas
    assert!(claves(&buscar("puller", Some("prensa-15/puller"), None)).is_empty());
    assert!(claves(&buscar("KM3", Some("prensa-15/puller"), None)).is_empty());
    // «prensa-1» no es el principio de «prensa-15»
    assert!(claves(&buscar("Y12", Some("prensa-1"), None)).is_empty());
}

#[test]
fn dentro_de_un_pdf() {
    assert_eq!(
        ordenadas(&buscar("P0304", Some(VARIADOR), None)),
        [format!("{VARIADOR}#1")]
    );
    // Mismas reglas: trozos, acentos y erratas
    let b = buscar("P030", Some(VARIADOR), None);
    assert_eq!(claves(&b), [format!("{VARIADOR}#1")]);
    assert_eq!(b.parciales[0].encontradas, ["P0304"]);
    assert_eq!(
        claves(&buscar("códigos", Some(VARIADOR), None)),
        [format!("{VARIADOR}#3")]
    );
    let b = buscar("sobrecoriente", Some(VARIADOR), None);
    assert_eq!(claves(&b), [format!("{VARIADOR}#3")]);
    // El nombre de su carpeta no da todas las páginas
    assert!(claves(&buscar("variadores", Some(VARIADOR), None)).is_empty());
}

#[test]
fn los_manuales_van_detras_de_los_esquemas() {
    let variador = fijo()
        .informe
        .tipos
        .iter()
        .find(|t| t.archivo.ends_with("altivar.pdf"))
        .unwrap();
    assert_eq!(variador.tipo, Some(Tipo::Manual));
    assert_eq!(variador.motivo, "carpeta variadores/");
    // La página del manual repite «rampa», pero el esquema va antes
    for dentro in [None, Some("prensa-15"), Some("prensa-15/puller")] {
        assert_eq!(
            claves(&buscar("rampa", dentro, None)),
            [
                "prensa-15/puller/electrico.pdf#2".to_string(),
                format!("{VARIADOR}#2")
            ],
            "{dentro:?}"
        );
    }
    assert_eq!(
        claves(&buscar("rampa", None, Some(Tipo::Manual))),
        [format!("{VARIADOR}#2")]
    );
}

#[test]
fn lectura_en_una_subcarpeta() {
    assert_eq!(
        fijo().informe.lectura[0].archivo,
        "puller/lectura/ciclo.pdf"
    );
    let ciclo = "prensa-15/puller/lectura/ciclo.pdf";
    // Fuera, solo por elementos; dentro, también por palabras
    assert!(!claves(&buscar("despacio", None, None)).contains(&format!("{ciclo}#1")));
    for dentro in ["prensa-15/puller/lectura", ciclo] {
        let b = buscar("despacio", Some(dentro), None);
        assert_eq!(claves(&b), [format!("{ciclo}#1")], "{dentro}");
        assert!(b.resultados[0].lectura);
        assert!(b.resultados[0].fragmento.iter().any(|t| t.resaltado));
    }
    let b = buscar("despasio", Some(ciclo), None);
    assert_eq!(claves(&b), [format!("{ciclo}#1")]);
}

#[test]
fn contenido_de_las_carpetas() {
    let de = |ruta| search::contenido_carpeta(&fijo().indice, ruta).unwrap();
    let sub = |nombre: &str, pdfs| Subcarpeta {
        nombre: nombre.into(),
        pdfs,
    };
    let raiz = de("").unwrap();
    assert_eq!(raiz.subcarpetas, [sub("prensa-15", 5), sub("prensa-5", 1)]);
    assert!(raiz.pdfs.is_empty());

    let maquina = de("prensa-15").unwrap();
    assert_eq!(
        maquina.subcarpetas,
        [sub("estiradora", 1), sub("puller", 3)]
    );
    assert_eq!(maquina.pdfs[0].archivo, "electrico.pdf");

    let puller = de("prensa-15/puller").unwrap();
    assert_eq!(
        puller.subcarpetas,
        [sub("lectura", 1), sub("variadores", 1)]
    );
    assert_eq!(puller.pdfs.len(), 1);

    let variadores = de("prensa-15/puller/variadores").unwrap();
    let pdf = &variadores.pdfs[0];
    assert_eq!(pdf.nombre, "altivar.pdf");
    assert_eq!(pdf.archivo, "puller/variadores/altivar.pdf");
    assert_eq!((pdf.paginas, pdf.tipo), (3, Some("manual")));

    for no in ["puller", "prensa-15/no", "prensa-1", "prensa-15/", VARIADOR] {
        assert_eq!(de(no), None, "{no}");
    }
}

#[test]
fn carpeta_escrita_a_mano() {
    let r = |t| search::resolver_carpeta(&fijo().indice, t);
    assert_eq!(r("prensa-15/puller").unwrap(), "prensa-15/puller");
    assert_eq!(
        r("prensa 15/Puller/Variadores/").unwrap(),
        "prensa-15/puller/variadores"
    );
    assert_eq!(r("P15/puller").unwrap(), "prensa-15/puller");
    assert_eq!(r("prensa5").unwrap(), "prensa-5");
    assert_eq!(r(VARIADOR).unwrap(), VARIADOR);
    let e = r("prensa 15/pulidora").unwrap_err().to_string();
    assert!(
        e.contains("prensa-15/puller, ") && !e.contains(".pdf"),
        "{e}"
    );
    assert!(r("").is_err());
}

// ---------- Web ----------

async fn pedir(uri: &str) -> (StatusCode, Vec<u8>) {
    let estado = web::Estado::new(&datos(), &fijo().indice)
        .unwrap()
        .con_sinonimos(Sinonimos::por_defecto());
    let req = Request::builder()
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8080")
        .body(Body::empty())
        .unwrap();
    let resp = web::router(estado).oneshot(req).await.unwrap();
    let estado = resp.status();
    let cuerpo = resp.into_body().collect().await.unwrap().to_bytes();
    (estado, cuerpo.to_vec())
}

async fn json(uri: &str) -> serde_json::Value {
    let (estado, cuerpo) = pedir(uri).await;
    assert_eq!(estado, StatusCode::OK, "{uri}");
    serde_json::from_slice(&cuerpo).unwrap()
}

#[tokio::test]
async fn web_de_carpetas() {
    for uri in ["/carpeta", "/carpeta/prensa-15/puller"] {
        let (estado, cuerpo) = pedir(uri).await;
        assert_eq!(estado, StatusCode::OK, "{uri}");
        assert!(String::from_utf8_lossy(&cuerpo).contains("carpeta.js"));
    }
    let v = json("/api/carpeta").await;
    assert_eq!(v["subcarpetas"][0]["nombre"], "prensa-15");
    let v = json("/api/carpeta?ruta=prensa-15/puller/variadores").await;
    assert_eq!(v["ruta"], "prensa-15/puller/variadores");
    assert_eq!(v["pdfs"][0]["paginas"], 3);
    // Y el PDF entero se abre
    assert_eq!(pedir(&format!("/pdf/{VARIADOR}")).await.0, StatusCode::OK);
}

#[tokio::test]
async fn web_busca_dentro() {
    let v = json("/api/buscar?q=Y12&dentro=prensa-5/puller").await;
    assert_eq!(v["resultados"].as_array().unwrap().len(), 1);
    let v = json(&format!("/api/buscar?q=rampa&dentro={VARIADOR}")).await;
    assert_eq!(v["resultados"][0]["pagina"], 2);
}

#[tokio::test]
async fn no_se_sale_de_los_datos() {
    for ruta in [
        "..",
        "../lectura",
        "prensa-15/..",
        "prensa-15/../../lectura",
        "/etc",
        "%2e%2e",
    ] {
        let (estado, _) = pedir(&format!("/api/carpeta?ruta={ruta}")).await;
        assert_eq!(estado, StatusCode::NOT_FOUND, "{ruta}");
        let v = json(&format!("/api/buscar?q=Y12&dentro={ruta}")).await;
        assert!(v["resultados"].as_array().unwrap().is_empty(), "{ruta}");
    }
    let (estado, _) = pedir("/pdf/prensa-15/puller/%2e%2e/%2e%2e/%2e%2e/x.pdf").await;
    assert_eq!(estado, StatusCode::NOT_FOUND);
}
