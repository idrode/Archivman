//! OCR de la página escaneada inventada (tests/fixtures/data/escaneos).
//! Necesita tesseract con inglés; si no está, el test avisa y no hace nada.

use std::path::Path;
use std::time::Instant;

use archivman::hojas::Hojas;
use archivman::index::{self, Pagina};
use archivman::ocr::Ocr;
use archivman::{search, web};

#[test]
fn escaneada_se_encuentra_con_ocr_y_la_cache_evita_repetirlo() {
    let datos = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/data");
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let ocr = match Ocr::nuevo(&cache) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("AVISO: test de OCR saltado ({e:#})");
            return;
        }
    };
    let indice = tmp.path().join("indice");
    let hojas = Hojas::por_defecto();

    let informe = index::indexar_con(&datos, &indice, &hojas, Some(&ocr)).unwrap();
    let escaneada = Pagina {
        maquina: "escaneos".into(),
        archivo: "fotocopia.pdf".into(),
        pagina: 1,
    };
    assert_eq!(informe.ocr, std::slice::from_ref(&escaneada));
    assert!(!informe.sin_texto.contains(&escaneada));
    // Las páginas en blanco de verdad siguen listadas
    assert_eq!(informe.sin_texto.len(), 7);
    assert!(informe.errores.is_empty(), "{:?}", informe.errores);

    // Horizontales y la vertical (pasada girada)
    for q in [
        "Y77",
        "KM9",
        "-KM9",
        "presostato",
        "hidraulico",
        "S55",
        "carrera",
    ] {
        let r = search::buscar(&indice, q, 10).unwrap();
        assert!(
            r.iter().any(|r| r.maquina == "escaneos" && r.ocr),
            "{q}: {:?}",
            r.iter().map(|r| (&r.maquina, r.pagina)).collect::<Vec<_>>()
        );
    }
    // Las páginas con texto de verdad no llevan la marca de OCR
    assert!(
        search::buscar(&indice, "KM3", 100)
            .unwrap()
            .iter()
            .all(|r| !r.ocr)
    );

    // Segunda vez: todo sale de la caché, sin volver a ejecutar tesseract
    let antes = Instant::now();
    let otra = index::indexar_con(&datos, &indice, &hojas, Some(&ocr)).unwrap();
    assert_eq!(otra.ocr, informe.ocr);
    assert!(
        antes.elapsed().as_secs() < 5,
        "con caché tardó {:?}",
        antes.elapsed()
    );

    // Marcas para el lector: cajas sobre la palabra en la hoja
    let estado = web::Estado::new(&datos, &indice)
        .unwrap()
        .con_ocr(Some(ocr.clone()));
    let marcas = |q: &str| -> Vec<serde_json::Value> {
        let v = pedir(
            web::router(estado.clone()),
            &format!("/api/marcas?maquina=escaneos&archivo=fotocopia.pdf&q={q}"),
        );
        let paginas = v.as_array().unwrap().clone();
        paginas
            .iter()
            .flat_map(|p| {
                assert_eq!(p["pagina"], 1);
                p["marcas"].as_array().unwrap().clone()
            })
            .collect()
    };
    let caja = |m: &serde_json::Value| -> [f64; 4] {
        ["x", "y", "w", "h"].map(|k| m[k].as_f64().unwrap())
    };
    // Y77: horizontal, en la segunda línea de arriba, hacia la izquierda
    let y77 = marcas("Y77");
    assert_eq!(y77.len(), 1, "{y77:?}");
    let [x, y, w, h] = caja(&y77[0]);
    assert!(
        (0.15..0.45).contains(&x) && (0.07..0.2).contains(&y),
        "{y77:?}"
    );
    assert!(w > h, "horizontal: {y77:?}");
    // -S55: vertical, a la derecha y por la mitad de abajo (pasada girada)
    let s55 = marcas("S55");
    assert_eq!(s55.len(), 1, "{s55:?}");
    let [x, y, w, h] = caja(&s55[0]);
    assert!(
        (0.78..0.92).contains(&x) && (0.45..0.8).contains(&y),
        "{s55:?}"
    );
    assert!(h > w, "vertical: {s55:?}");
    // Varias palabras a la vez; nada que no esté
    assert_eq!(marcas("Y77+KM9").len(), 2);
    assert!(marcas("KM3").is_empty());
}

/// Petición GET al router; devuelve el JSON.
fn pedir(app: axum::Router, uri: &str) -> serde_json::Value {
    use axum::body::Body;
    use axum::http::{Request, header};
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let req = Request::builder()
            .uri(uri)
            .header(header::HOST, "127.0.0.1:8080")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert!(resp.status().is_success(), "{uri}: {}", resp.status());
        let cuerpo = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&cuerpo).unwrap()
    })
}

#[test]
fn un_indexado_que_falla_no_borra_el_indice_anterior() {
    let datos = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/data");
    let tmp = tempfile::tempdir().unwrap();
    let indice = tmp.path().join("indice");
    index::indexar(&datos, &indice).unwrap();
    // Datos que no existen: falla, y el índice de antes sigue sirviendo
    assert!(index::indexar(&tmp.path().join("no-existe"), &indice).is_err());
    assert!(!search::buscar(&indice, "KM3", 10).unwrap().is_empty());
    // Un `.nuevo` a medias de una vez que se cortó no estorba
    std::fs::create_dir_all(tmp.path().join("indice.nuevo")).unwrap();
    index::indexar(&datos, &indice).unwrap();
    assert!(!tmp.path().join("indice.nuevo").exists());
    assert!(!search::buscar(&indice, "KM3", 10).unwrap().is_empty());
}
