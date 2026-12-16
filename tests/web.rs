//! Tests del servidor web contra los PDFs inventados de tests/fixtures.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archivman::sinonimos::Sinonimos;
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
    // Sinónimos de por defecto, no los de ~/.config del usuario
    let estado = web::Estado::new(&datos(), indice())
        .unwrap()
        .con_sinonimos(Sinonimos::por_defecto());
    web::router(estado)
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
    let carpetas: Vec<&str> = v["maquinas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["carpeta"].as_str().unwrap())
        .collect();
    assert_eq!(
        carpetas,
        [
            "escaneos",
            "nave-norte",
            "plegadora12",
            "prensa-15",
            "prensa-5",
            "presse-07"
        ]
    );
    // Con los alias de la ficha
    assert_eq!(
        v["maquinas"][3]["alias"],
        serde_json::json!(["prensa quince", "P15", "presse 15"])
    );
    assert_eq!(v["maquinas"][0]["alias"], serde_json::json!([]));
    // Tipos que hay en el índice, para el segundo selector
    assert_eq!(
        v["tipos"],
        serde_json::json!([
            {"clave": "electrico", "nombre": "eléctrico"},
            {"clave": "hidraulico", "nombre": "hidráulico"}
        ])
    );
    // Solo la máquina elegida (nombre exacto, escrito de otra forma o alias)
    for m in ["prensa-15", "prensa+15", "PRENSA15", "P15"] {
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
    // Título de hoja y tipo en el resultado
    let v = pedir("/api/buscar?q=KM8").await.json();
    assert_eq!(v["resultados"][0]["titulo"], "Motors");
    assert_eq!(v["resultados"][0]["tipo"], "eléctrico");
    let html = pedir("/").await.texto();
    assert!(html.contains("id=\"maquina\"") && html.contains("id=\"tipo\""));
}

#[tokio::test]
async fn api_filtro_por_tipo() {
    let v = pedir("/api/buscar?q=Y12&tipo=hidraulico").await.json();
    let res = v["resultados"].as_array().unwrap();
    let paginas: Vec<_> = res.iter().filter(|r| r["nota"] == false).collect();
    assert_eq!(paginas.len(), 1, "{v}");
    assert_eq!(paginas[0]["archivo"], "hidraulico.pdf");
    assert_eq!(paginas[0]["tipo"], "hidráulico");
    // Tipo desconocido: error claro
    let r = pedir("/api/buscar?q=Y12&tipo=plano").await;
    assert_eq!(r.estado, StatusCode::BAD_REQUEST);
    assert!(r.json()["error"].as_str().unwrap().contains("hidráulico"));
}

#[tokio::test]
async fn api_notas_sinonimos_y_erratas() {
    // La nota de la ficha va primero
    let v = pedir("/api/buscar?q=KM3").await.json();
    assert_eq!(v["resultados"][0]["nota"], true);
    assert_eq!(v["resultados"][0]["archivo"], "ficha.md");
    assert_eq!(v["resultados"][0]["titulo"], "Averías conocidas");
    // Sinónimos (los de por defecto): bomba encuentra pump y lo dice
    let v = pedir("/api/buscar?q=bomba&maquina=plegadora12")
        .await
        .json();
    let res = v["resultados"].as_array().unwrap();
    assert!(!res.is_empty(), "{v}");
    assert!(
        res.iter()
            .all(|r| r["equivalentes"] == serde_json::json!(["pump"])),
        "{v}"
    );
    // Erratas: aviso listo para enseñar
    let v = pedir("/api/buscar?q=cilimdro").await.json();
    assert_eq!(v["aviso"], "Sin «cilimdro»; resultados para «cilindro».");
    assert_eq!(
        v["correcciones"],
        serde_json::json!([{"escrita": "cilimdro", "buscada": "cilindro"}])
    );
    assert!(!v["resultados"].as_array().unwrap().is_empty());
    // Sin errata, sin aviso
    assert!(
        pedir("/api/buscar?q=cilindro")
            .await
            .json()
            .get("aviso")
            .is_none()
    );
    // Trozos: lo que contiene lo escrito, para elegir
    let v = pedir("/api/buscar?q=cilind").await.json();
    assert_eq!(v["parciales"][0]["escrita"], "cilind", "{v}");
    assert_eq!(v["parciales"][0]["encontradas"][0], "cilindro", "{v}");
    let v = pedir("/api/buscar?q=cilindro").await.json();
    assert!(v.get("parciales").is_none());
    assert_eq!(pedir("/static/parciales.js").await.estado, StatusCode::OK);
}

#[tokio::test]
async fn ficha_entera() {
    let r = pedir("/ficha/prensa-15").await;
    assert_eq!(r.estado, StatusCode::OK);
    assert!(r.texto().contains("/static/ficha.js"));
    assert_eq!(pedir("/static/ficha.js").await.estado, StatusCode::OK);
    let v = pedir("/api/ficha?maquina=prensa-15").await.json();
    assert_eq!(v["maquina"], "prensa-15");
    let bloques = v["bloques"].as_array().unwrap();
    assert!(bloques.contains(&serde_json::json!({
        "clase": "alias", "alias": ["prensa quince", "P15", "presse 15"]
    })));
    let notas: Vec<_> = bloques.iter().filter(|b| b["clase"] == "nota").collect();
    assert_eq!(notas.len(), 2);
    assert_eq!(notas[0]["n"], 1);
    // Máquina sin ficha
    assert_eq!(
        pedir("/api/ficha?maquina=prensa-5").await.estado,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn ficha_solo_dentro_de_los_datos() {
    for m in [
        "..",
        "..%2F..",
        "..%2F..%2F..%2Ftests%2Ffixtures%2Fdata%2Fprensa-15",
        "prensa-15%2F..%2Fpresse-07",
        "%2Fetc",
        ".oculta",
        "",
    ] {
        let uri = format!("/api/ficha?maquina={m}");
        assert_eq!(pedir(&uri).await.estado, StatusCode::NOT_FOUND, "{uri}");
    }
    // Un enlace que sale de los datos tampoco
    let fuera = tempfile::tempdir().unwrap();
    std::fs::write(fuera.path().join("ficha.md"), "secreto").unwrap();
    let datos_tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir(datos_tmp.path().join("maquina")).unwrap();
    std::os::unix::fs::symlink(
        fuera.path().join("ficha.md"),
        datos_tmp.path().join("maquina/ficha.md"),
    )
    .unwrap();
    let app = web::router(web::Estado::new(datos_tmp.path(), indice()).unwrap());
    let r = pedir_con(app, "/api/ficha?maquina=maquina", &[]).await;
    assert_eq!(r.estado, StatusCode::NOT_FOUND);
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

fn cabecera(r: &Resp, nombre: header::HeaderName) -> &str {
    r.cabeceras.get(nombre).map_or("", |v| v.to_str().unwrap())
}

/// Lo que el navegador ya tiene no se vuelve a bajar: ETag y 304.
#[tokio::test]
async fn embebidos_con_etag_y_304() {
    for ruta in [
        "/",
        "/static/app.js",
        "/ficha/prensa-15",
        "/vendor/pdfjs/build/pdf.worker.mjs",
        "/vendor/pdfjs/web/viewer.html",
    ] {
        let r = pedir(ruta).await;
        assert_eq!(r.estado, StatusCode::OK, "{ruta}");
        let etag = cabecera(&r, header::ETAG).to_string();
        assert!(etag.starts_with("W/\""), "{ruta}: {etag:?}");

        let r = pedir_con(app(), ruta, &[("if-none-match", &etag)]).await;
        assert_eq!(r.estado, StatusCode::NOT_MODIFIED, "{ruta}");
        assert!(r.cuerpo.is_empty(), "{ruta}");
        assert_eq!(cabecera(&r, header::ETAG), etag, "{ruta}");
        // También sin W/ (algunos proxies lo quitan) y entre otros
        let fuerte = etag.trim_start_matches("W/");
        let lista = format!("\"otro\", {fuerte}");
        let r = pedir_con(app(), ruta, &[("if-none-match", &lista)]).await;
        assert_eq!(r.estado, StatusCode::NOT_MODIFIED, "{ruta}");

        // Otro ETag: se manda entero
        let r = pedir_con(app(), ruta, &[("if-none-match", "W/\"viejo\"")]).await;
        assert_eq!(r.estado, StatusCode::OK, "{ruta}");
        assert!(!r.cuerpo.is_empty(), "{ruta}");
    }
    // Contenidos distintos, ETag distinto
    let a = pedir("/static/app.js").await;
    let b = pedir("/static/visor.js").await;
    assert_ne!(cabecera(&a, header::ETAG), cabecera(&b, header::ETAG));
}

/// PDF.js (versión fija) se guarda una semana; lo nuestro se revalida siempre.
#[tokio::test]
async fn cache_de_pdfjs_y_de_lo_propio() {
    for ruta in [
        "/vendor/pdfjs/build/pdf.mjs",
        "/vendor/pdfjs/web/viewer.css",
    ] {
        let r = pedir(ruta).await;
        assert_eq!(
            cabecera(&r, header::CACHE_CONTROL),
            "public, max-age=604800",
            "{ruta}"
        );
    }
    // El visor lleva nuestro script inyectado: como lo propio
    for ruta in [
        "/",
        "/static/app.js",
        "/static/iconos.js",
        "/vendor/pdfjs/web/viewer.html",
    ] {
        let r = pedir(ruta).await;
        assert_eq!(cabecera(&r, header::CACHE_CONTROL), "no-cache", "{ruta}");
    }
}

#[tokio::test]
async fn comprime_web_pero_no_pdfs() {
    let gz = [("accept-encoding", "gzip")];
    let entero = pedir("/vendor/pdfjs/build/pdf.worker.mjs").await;
    let r = pedir_con(app(), "/vendor/pdfjs/build/pdf.worker.mjs", &gz).await;
    assert_eq!(cabecera(&r, header::CONTENT_ENCODING), "gzip");
    assert!(
        r.cuerpo.len() * 3 < entero.cuerpo.len(),
        "{} de {}",
        r.cuerpo.len(),
        entero.cuerpo.len()
    );
    for ruta in ["/", "/static/app.css", "/api/buscar?q=KM3"] {
        let r = pedir_con(app(), ruta, &gz).await;
        assert_eq!(cabecera(&r, header::CONTENT_ENCODING), "gzip", "{ruta}");
    }
    let br = pedir_con(app(), "/static/app.js", &[("accept-encoding", "br")]).await;
    assert_eq!(cabecera(&br, header::CONTENT_ENCODING), "br");
    // Sin pedirlo, sin comprimir
    let r = pedir("/static/app.js").await;
    assert_eq!(cabecera(&r, header::CONTENT_ENCODING), "");

    // Los PDF van tal cual, enteros y por rangos
    let r = pedir_con(app(), "/pdf/prensa-15/electrico.pdf", &gz).await;
    assert_eq!(r.estado, StatusCode::OK);
    assert_eq!(cabecera(&r, header::CONTENT_ENCODING), "");
    assert!(r.cuerpo.starts_with(b"%PDF-"));
    let r = pedir_con(
        app(),
        "/pdf/nave-norte/esquemas-nave.pdf",
        &[("accept-encoding", "gzip, br"), ("range", "bytes=0-99")],
    )
    .await;
    assert_eq!(r.estado, StatusCode::PARTIAL_CONTENT);
    assert_eq!(cabecera(&r, header::CONTENT_ENCODING), "");
    assert_eq!(r.cuerpo.len(), 100);
}
