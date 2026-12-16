//! Referencias cruzadas contra el PDF inventado tests/fixtures/cruzadas/
//! linea-8/esquema.pdf (lo genera tests/fixtures/generar.py). La hoja del
//! cajetín no es la página del PDF: delante hay portada e índice.
//!
//!   pág. PDF  1  2  3   4   5   6
//!   hoja      -  -  10  11  12  13

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archivman::cruzadas::Marca;
use archivman::index::{self, CruzadasPdf, Informe};
use archivman::search::{self, Opciones, Resultado};
use archivman::sinonimos::Sinonimos;
use archivman::web;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

fn datos() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cruzadas")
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
        let informe = index::indexar(&datos(), &indice).expect("indexar");
        Fijo {
            _tmp: tmp,
            indice,
            informe,
        }
    })
}

fn buscar(consulta: &str) -> Vec<Resultado> {
    let sinonimos = Sinonimos::por_defecto();
    let op = Opciones {
        maquina: None,
        dentro: None,
        tipo: None,
        sinonimos: &sinonimos,
        erratas: true,
        parciales: true,
        limite: 20,
    };
    search::buscar_con(&fijo().indice, consulta, &op)
        .unwrap()
        .resultados
}

/// (referencia, hoja, columna, página de destino)
fn saltos(r: &Resultado) -> Vec<(&str, u64, u32, Option<u64>)> {
    r.saltos
        .iter()
        .map(|m| (m.referencia.as_str(), m.hoja, m.columna, m.destino))
        .collect()
}

fn resultado(resultados: &[Resultado], pagina: u64) -> &Resultado {
    resultados
        .iter()
        .find(|r| r.pagina == pagina)
        .unwrap_or_else(|| panic!("sin la página {pagina}"))
}

#[test]
fn informe_de_index() {
    let c = &fijo().informe.cruzadas;
    assert_eq!(
        c.as_slice(),
        [CruzadasPdf {
            maquina: "linea-8".into(),
            archivo: "esquema.pdf".into(),
            paginas: 6,
            con_hoja: 4,
            // hoja 10: 1; 11: 3; 12: 4 (tabla de contactos); 13: 5
            marcas: 13,
            // -S9 /99.1 lleva a una hoja que no existe
            con_destino: 12,
            // //11.05 suelta
            sin_referencia: 1,
            hojas_repetidas: vec![],
        }]
    );
    let lineas = index::lineas_cruzadas(c);
    assert!(lineas[0].contains("13 marcas, 12 con salto"), "{lineas:?}");
    assert!(lineas[0].contains("1 a hojas que no están"), "{lineas:?}");
    assert!(
        lineas[0].contains("nº de hoja en 4 de 6 páginas"),
        "{lineas:?}"
    );
}

#[test]
fn ida_y_vuelta_de_una_entrada_de_plc() {
    let r = buscar("I:5.2");
    let paginas: Vec<u64> = r.iter().map(|r| r.pagina).collect();
    assert_eq!(paginas.len(), 2, "{paginas:?}");
    // Tarjeta (hoja 11, pág. 4) -> sensor (hoja 13, pág. 6) y vuelta
    let tarjeta = resultado(&r, 4);
    assert_eq!(tarjeta.hoja, Some(11));
    assert_eq!(saltos(tarjeta), [("I:5.2", 13, 5, Some(6))]);
    let sensor = resultado(&r, 6);
    assert_eq!(sensor.hoja, Some(13));
    assert_eq!(saltos(sensor), [("I:5.2", 11, 2, Some(4))]);
}

#[test]
fn marca_pegada_a_su_referencia() {
    let r = buscar("I:5.4");
    assert_eq!(saltos(resultado(&r, 4)), [("I:5.4", 13, 8, Some(6))]);
}

#[test]
fn prefijo_de_direccion_da_todos_sus_saltos() {
    let r = buscar("I:5");
    let refs: Vec<&str> = saltos(resultado(&r, 4)).iter().map(|s| s.0).collect();
    assert_eq!(refs, ["I:5.2", "I:5.3", "I:5.4"]);
}

#[test]
fn la_bobina_sale_primero() {
    // A la hoja 12 (bobina) llevan las marcas de las hojas 10 y 13; a las
    // de los contactos, solo la tabla de la bobina
    let r = buscar("KM1");
    assert_eq!(
        r[0].pagina,
        5,
        "{:?}",
        r.iter().map(|r| r.pagina).collect::<Vec<_>>()
    );
    // Su tabla de contactos: a la hoja 10 (tres contactos, un salto) y a la 13
    assert_eq!(
        saltos(&r[0]),
        [("-KM1", 10, 2, Some(3)), ("-KM1", 13, 3, Some(6))]
    );
    assert_eq!(saltos(resultado(&r, 3)), [("-KM1", 12, 4, Some(5))]);
}

#[test]
fn sin_destino_y_sin_saltos_de_otras_referencias() {
    let r = buscar("S9");
    assert_eq!(saltos(resultado(&r, 6)), [("-S9", 99, 1, None)]);
    // Buscando una palabra no salen saltos
    assert!(buscar("Presostato").iter().all(|r| r.saltos.is_empty()));
}

#[test]
fn texto_de_un_salto() {
    let m = |destino| Marca {
        referencia: "I:5.2".into(),
        hoja: 13,
        columna: 5,
        destino,
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };
    assert_eq!(
        search::texto_salto(&m(Some(6))),
        "I:5.2 → hoja 13, col. 5 (pág. 6)"
    );
    assert_eq!(
        search::texto_salto(&m(None)),
        "I:5.2 → hoja 13, col. 5 (no está en este PDF)"
    );
}

#[test]
fn marcas_de_un_pdf_para_el_lector() {
    let p = search::cruzadas_pdf(&fijo().indice, "linea-8", "esquema.pdf").unwrap();
    let hojas: Vec<(u64, Option<u64>)> = p.iter().map(|p| (p.pagina, p.hoja)).collect();
    assert_eq!(
        hojas,
        [(3, Some(10)), (4, Some(11)), (5, Some(12)), (6, Some(13))]
    );
    let sensores = &p[3].marcas;
    let refs: Vec<(&str, Option<u64>)> = sensores
        .iter()
        .map(|m| (m.referencia.as_str(), m.destino))
        .collect();
    // De arriba abajo; la suelta lleva a su hoja igualmente
    assert_eq!(
        refs,
        [
            ("I:5.2", Some(4)),
            ("-KM1", Some(5)),
            ("I:5.3", Some(4)),
            ("-S9", None),
            ("", Some(4)),
        ]
    );
    // Cajas dentro de la página, en fracciones
    for m in sensores {
        assert!(
            m.x > 0.0 && m.x + m.w < 1.0 && m.y > 0.0 && m.y + m.h < 1.0,
            "{m:?}"
        );
    }
    assert!(
        search::cruzadas_pdf(&fijo().indice, "linea-8", "otro.pdf")
            .unwrap()
            .is_empty()
    );
}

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
    let cuerpo = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (estado, cuerpo)
}

#[tokio::test]
async fn api_cruzadas() {
    let (estado, cuerpo) = pedir("/api/cruzadas?maquina=linea-8&archivo=esquema.pdf").await;
    assert_eq!(estado, StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&cuerpo).unwrap();
    let tarjeta = &v[1];
    assert_eq!(tarjeta["pagina"], 4);
    assert_eq!(tarjeta["hoja"], 11);
    assert_eq!(tarjeta["marcas"][0]["referencia"], "I:5.2");
    assert_eq!(tarjeta["marcas"][0]["hoja"], 13);
    assert_eq!(tarjeta["marcas"][0]["columna"], 5);
    assert_eq!(tarjeta["marcas"][0]["destino"], 6);
    // Sin destino: el campo no va
    let s9 = &v[3]["marcas"][3];
    assert_eq!(s9["referencia"], "-S9");
    assert!(s9.get("destino").is_none(), "{s9}");

    // Solo PDFs que existen dentro de los datos
    for uri in [
        "/api/cruzadas?maquina=linea-8&archivo=no-existe.pdf",
        "/api/cruzadas?maquina=..&archivo=etc/passwd",
        "/api/cruzadas?maquina=linea-8&archivo=../../data/prensa-15/electrico.pdf",
    ] {
        assert_eq!(pedir(uri).await.0, StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn api_buscar_lleva_hoja_y_saltos() {
    let (estado, cuerpo) = pedir("/api/buscar?q=I%3A5.2").await;
    assert_eq!(estado, StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&cuerpo).unwrap();
    let tarjeta = v["resultados"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["pagina"] == 4)
        .unwrap();
    assert_eq!(tarjeta["hoja"], 11);
    assert_eq!(tarjeta["saltos"][0]["destino"], 6);
}
