//! Tests del servidor web contra los PDFs inventados de tests/fixtures.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archivman::{index, web};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

fn datos() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/data")
}

/// Índice de los fixtures, creado una sola vez.
fn indice() -> &'static Path {
    static INDICE: OnceLock<(tempfile::TempDir, PathBuf)> = OnceLock::new();
    &INDICE
        .get_or_init(|| {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("indice");
            index::indexar(&datos(), &dir).expect("indexar fixtures");
            (tmp, dir)
        })
        .1
}

fn app() -> Router {
    web::router(web::Estado::new(&datos(), indice()).unwrap())
}

struct Resp {
    estado: StatusCode,
    tipo: String,
    cuerpo: Vec<u8>,
    cabeceras: axum::http::HeaderMap,
}

impl Resp {
    fn texto(&self) -> String {
        String::from_utf8_lossy(&self.cuerpo).into_owned()
    }
    fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.cuerpo).unwrap()
    }
}

async fn pedir_con(app: Router, uri: &str, extra: &[(&str, &str)]) -> Resp {
    let mut req = Request::builder()
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8080");
    for (k, v) in extra {
        req = req.header(*k, *v);
    }
    let resp = app.oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
    let estado = resp.status();
    let cabeceras = resp.headers().clone();
    let tipo = cabeceras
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
    Resp {
        estado,
        tipo,
        cuerpo,
        cabeceras,
    }
}

async fn pedir(uri: &str) -> Resp {
    pedir_con(app(), uri, &[]).await
}

#[tokio::test]
async fn pagina_de_busqueda() {
    let r = pedir("/").await;
    assert_eq!(r.estado, StatusCode::OK);
    assert!(r.tipo.starts_with("text/html"));
    assert!(r.texto().contains("id=\"q\""));
    assert!(r.cabeceras.contains_key(header::CONTENT_SECURITY_POLICY));
    assert_eq!(r.cabeceras[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(pedir("/static/app.js").await.estado, StatusCode::OK);
}

#[tokio::test]
async fn api_busca_referencias() {
    for q in ["-KM3", "X1%3A15", "%3DA1%2BP2-KM3", "%25Q1.2", "prensa+15"] {
        let r = pedir(&format!("/api/buscar?q={q}")).await;
        assert_eq!(r.estado, StatusCode::OK, "{q}: {}", r.texto());
        let v = r.json();
        let res = v["resultados"].as_array().unwrap();
        assert!(!res.is_empty(), "{q}");
        let primero = &res[0];
        assert!(primero["maquina"].is_string());
        assert!(primero["pagina"].as_u64().unwrap() >= 1);
        assert!(
            primero["fragmento"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["resaltado"] == true),
            "{q}: {primero}"
        );
    }
    let v = pedir("/api/buscar?q=KA97").await.json();
    let res = v["resultados"].as_array().unwrap();
    assert_eq!(res.len(), 1);
    assert_eq!(res[0]["pagina"], 13);
    // Consulta vacía: lista vacía, sin error
    let v = pedir("/api/buscar?q=").await.json();
    assert!(v["resultados"].as_array().unwrap().is_empty());
    // Límite
    let v = pedir("/api/buscar?q=KM3&limite=2").await.json();
    assert_eq!(v["resultados"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn api_maquinas_y_filtro() {
    let r = pedir("/api/maquinas").await;
    assert_eq!(r.estado, StatusCode::OK);
    let v = r.json();
    assert_eq!(
        v["maquinas"],
        serde_json::json!([
            "escaneos",
            "nave-norte",
            "plegadora12",
            "prensa-15",
            "prensa-5",
            "presse-07"
        ])
    );
    // Solo la máquina elegida (nombre exacto o escrito de otra forma)
    for m in ["prensa-15", "prensa+15", "PRENSA15"] {
        let v = pedir(&format!("/api/buscar?q=KM3&maquina={m}"))
            .await
            .json();
        let res = v["resultados"].as_array().unwrap();
        assert!(!res.is_empty(), "{m}");
        assert!(res.iter().all(|r| r["maquina"] == "prensa-15"), "{m}: {v}");
    }
    // Vacía = todas
    let v = pedir("/api/buscar?q=KM3&maquina=").await.json();
    let res = v["resultados"].as_array().unwrap();
    assert!(res.iter().any(|r| r["maquina"] != "prensa-15"));
    // Desconocida: error claro
    let r = pedir("/api/buscar?q=KM3&maquina=torno").await;
    assert_eq!(r.estado, StatusCode::BAD_REQUEST);
    assert!(r.json()["error"].as_str().unwrap().contains("torno"));
    // Título de hoja en el resultado
    let v = pedir("/api/buscar?q=KM8").await.json();
    assert_eq!(v["resultados"][0]["titulo"], "Motors");
    assert!(pedir("/").await.texto().contains("id=\"maquina\""));
}

#[tokio::test]
async fn pdf_completo_y_por_rangos() {
    let r = pedir("/pdf/prensa-15/electrico.pdf").await;
    assert_eq!(r.estado, StatusCode::OK);
    assert_eq!(r.tipo, "application/pdf");
    assert!(r.cuerpo.starts_with(b"%PDF-"));

    let r = pedir_con(
        app(),
        "/pdf/nave-norte/esquemas-nave.pdf",
        &[("range", "bytes=0-99")],
    )
    .await;
    assert_eq!(r.estado, StatusCode::PARTIAL_CONTENT);
    assert_eq!(r.cuerpo.len(), 100);
    assert!(r.cabeceras.contains_key(header::CONTENT_RANGE));
}

#[tokio::test]
async fn no_sirve_nada_fuera_de_los_datos() {
    for uri in [
        "/pdf/prensa-15/..%2F..%2F..%2FCargo.toml",
        "/pdf/prensa-15/..%2F..%2Fdata%2Fprensa-15%2Felectrico.pdf",
        "/pdf/..%2F..%2F..%2Ftests/fixtures/data/prensa-15/electrico.pdf",
        "/pdf/prensa-15/%2E%2E/hidraulico.pdf",
        "/pdf/prensa-15/ficha.md",
        "/pdf/prensa-15/no-existe.pdf",
        "/pdf/prensa-15/%2Fetc%2Fpasswd",
        "/pdf/.oculta/x.pdf",
    ] {
        let r = pedir(uri).await;
        assert_eq!(r.estado, StatusCode::NOT_FOUND, "{uri}");
    }
    // Las marcas de OCR tampoco: mismas comprobaciones de ruta
    for (maquina, archivo) in [
        ("prensa-15", "..%2F..%2F..%2FCargo.toml"),
        ("..", "prensa-15%2Felectrico.pdf"),
        ("prensa-15", "%2Fetc%2Fpasswd"),
        ("prensa-15", "ficha.md"),
        ("prensa-15", "no-existe.pdf"),
    ] {
        let uri = format!("/api/marcas?maquina={maquina}&archivo={archivo}&q=KM3");
        assert_eq!(pedir(&uri).await.estado, StatusCode::NOT_FOUND, "{uri}");
    }
    // Un PDF que sí existe, sin OCR guardado: lista vacía
    let app = web::router(web::Estado::new(&datos(), indice()).unwrap().con_ocr(None));
    let r = pedir_con(
        app,
        "/api/marcas?maquina=prensa-15&archivo=electrico.pdf&q=KM3",
        &[],
    )
    .await;
    assert_eq!(r.estado, StatusCode::OK);
    assert_eq!(r.json(), serde_json::json!([]));
}

#[tokio::test]
async fn no_sigue_enlaces_que_salen_de_los_datos() {
    let fuera = tempfile::tempdir().unwrap();
    std::fs::copy(
        datos().join("prensa-15/electrico.pdf"),
        fuera.path().join("secreto.pdf"),
    )
    .unwrap();

    let datos_tmp = tempfile::tempdir().unwrap();
    let maquina = datos_tmp.path().join("maquina");
    std::fs::create_dir(&maquina).unwrap();
    std::fs::copy(
        datos().join("prensa-15/electrico.pdf"),
        maquina.join("bueno.pdf"),
    )
    .unwrap();
    std::os::unix::fs::symlink(fuera.path().join("secreto.pdf"), maquina.join("enlace.pdf"))
        .unwrap();

    let app = web::router(web::Estado::new(datos_tmp.path(), indice()).unwrap());
    assert_eq!(
        pedir_con(app.clone(), "/pdf/maquina/bueno.pdf", &[])
            .await
            .estado,
        StatusCode::OK
    );
    assert_eq!(
        pedir_con(app, "/pdf/maquina/enlace.pdf", &[]).await.estado,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn host_ajeno_rechazado() {
    let mut req = Request::builder().uri("/api/buscar?q=KM3");
    req = req.header(header::HOST, "evil.example.com");
    let resp = app()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    let ok = pedir_con(app(), "/", &[("host", "igtoo.tailnet.ts.net")]).await;
    assert_eq!(ok.estado, StatusCode::OK);
}

#[tokio::test]
async fn sin_indice_avisa_y_la_pagina_funciona() {
    let tmp = tempfile::tempdir().unwrap();
    let app = web::router(web::Estado::new(&datos(), &tmp.path().join("nada")).unwrap());
    assert_eq!(
        pedir_con(app.clone(), "/", &[]).await.estado,
        StatusCode::OK
    );
    let r = pedir_con(app, "/api/buscar?q=KM3", &[]).await;
    assert_eq!(r.estado, StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        r.json()["error"]
            .as_str()
            .unwrap()
            .contains("archivman index")
    );
}

#[tokio::test]
async fn pdfjs_embebido_con_nuestro_script() {
    let r = pedir("/vendor/pdfjs/web/viewer.html").await;
    assert_eq!(r.estado, StatusCode::OK);
    let html = r.texto();
    assert!(html.contains("/static/visor.js"));
    assert!(
        !r.cabeceras.contains_key(header::CONTENT_SECURITY_POLICY),
        "PDF.js trae su CSP"
    );

    for (ruta, tipo) in [
        ("/vendor/pdfjs/build/pdf.mjs", "text/javascript"),
        ("/vendor/pdfjs/build/pdf.worker.mjs", "text/javascript"),
        ("/vendor/pdfjs/web/viewer.mjs", "text/javascript"),
        ("/vendor/pdfjs/web/viewer.css", "text/css"),
        ("/vendor/pdfjs/web/locale/es-ES/viewer.ftl", ""),
        ("/vendor/pdfjs/web/wasm/openjpeg.wasm", "application/wasm"),
        ("/static/visor.js", "text/javascript"),
    ] {
        let r = pedir(ruta).await;
        assert_eq!(r.estado, StatusCode::OK, "{ruta}");
        assert!(r.tipo.starts_with(tipo), "{ruta}: {}", r.tipo);
    }
    assert_eq!(
        pedir("/vendor/pdfjs/../Cargo.toml").await.estado,
        StatusCode::NOT_FOUND
    );
}
