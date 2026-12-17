//! Hojas de cálculo: cada fila es un resultado. Los Excel, inventados, se
//! crean aquí mismo en una carpeta temporal; el PDF es el de tests/fixtures.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archivman::index::{self, Informe};
use archivman::search::{self, Busqueda, MAX_FILAS, Opciones, Resultado};
use archivman::sinonimos::Sinonimos;
use archivman::tipos::Tipo;
use archivman::{tablas, web};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use tower::ServiceExt;

struct Fijo {
    _tmp: tempfile::TempDir,
    datos: PathBuf,
    indice: PathBuf,
    informe: Informe,
}

fn escribir_filas(hoja: &mut rust_xlsxwriter::Worksheet, desde: u32, filas: &[&[&str]]) {
    for (i, fila) in filas.iter().enumerate() {
        for (j, celda) in fila.iter().enumerate() {
            hoja.write_string(desde + i as u32, j as u16, *celda)
                .unwrap();
        }
    }
}

/// `leyenda.xlsx`: título, cabecera en la fila 3, un apartado y una celda
/// combinada; otra hoja con números y fechas, y una vacía.
fn leyenda(ruta: &Path) {
    let mut libro = Workbook::new();
    let h = libro.add_worksheet().set_name("Válvulas").unwrap();
    escribir_filas(
        h,
        0,
        &[
            &["Leyenda de la prensa"],
            &[],
            &["Referencia", "Descripción", "Grupo"],
            &["-Y77", "Electroválvula de subida", ""],
            &["-Y78", "Electroválvula de bajada", ""],
            &["KM3", "Contactor de la leyenda", "Armario"],
            &["DETECTORES"],
            &["B1.4", "Détecteur de présence", "Mesa"],
        ],
    );
    h.merge_range(3, 2, 4, 2, "Grupo zafiro", &Format::new())
        .unwrap();

    let h = libro.add_worksheet().set_name("Recambios").unwrap();
    escribir_filas(h, 0, &[&["Código", "Pieza", "Cantidad", "Fecha"]]);
    h.write_number(1, 0, 4815.0).unwrap();
    h.write_string(1, 1, "Junta de electroválvula").unwrap();
    h.write_number(1, 2, 2.5).unwrap();
    let fecha = Format::new().set_num_format("dd/mm/yyyy");
    let dia = ExcelDateTime::from_ymd(2025, 2, 3).unwrap();
    h.write_datetime_with_format(1, 3, &dia, &fecha).unwrap();
    for i in 0..10 {
        h.write_number(2 + i, 0, 5000 + i).unwrap();
        h.write_string(2 + i, 1, "Rodamiento esmeralda").unwrap();
    }

    libro.add_worksheet().set_name("Apuntes").unwrap();
    libro.save(ruta).unwrap();
}

fn fijo() -> &'static Fijo {
    static FIJO: OnceLock<Fijo> = OnceLock::new();
    FIJO.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let datos = tmp.path().join("datos");
        let maquina = datos.join("prensa18");
        fs::create_dir_all(maquina.join("puller")).unwrap();
        leyenda(&maquina.join("leyenda.xlsx"));
        fs::copy(
            maquina.join("leyenda.xlsx"),
            maquina.join("puller/Otra.XLSX"),
        )
        .unwrap();
        fs::write(maquina.join("rota.xlsx"), "esto no es un Excel").unwrap();
        fs::write(maquina.join("~$leyenda.xlsx"), "abierto").unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/data");
        fs::create_dir(datos.join("prensa-15")).unwrap();
        fs::copy(
            fixtures.join("prensa-15/electrico.pdf"),
            datos.join("prensa-15/electrico.pdf"),
        )
        .unwrap();
        fs::write(tmp.path().join("fuera.xlsx"), "fuera").unwrap();
        let indice = tmp.path().join("indice");
        let informe = index::indexar(&datos, &indice).unwrap();
        Fijo {
            _tmp: tmp,
            datos,
            indice,
            informe,
        }
    })
}

fn buscar_con(consulta: &str, dentro: Option<&str>, tipo: Option<Tipo>) -> Busqueda {
    let sinonimos = Sinonimos::por_defecto();
    let op = Opciones {
        maquina: None,
        dentro,
        tipo,
        sinonimos: &sinonimos,
        erratas: true,
        parciales: true,
        limite: 30,
    };
    search::buscar_con(&fijo().indice, consulta, &op).unwrap()
}

/// Filas de `leyenda.xlsx` (sin su copia del puller): `hoja#fila`.
fn filas(consulta: &str) -> Vec<String> {
    let dentro = "prensa18/leyenda.xlsx";
    buscar_con(consulta, Some(dentro), None)
        .resultados
        .iter()
        .map(|r| format!("{}#{}", r.tabla.as_deref().unwrap_or("?"), r.pagina))
        .collect()
}

fn texto(r: &Resultado) -> String {
    r.fragmento.iter().map(|t| t.texto.as_str()).collect()
}

#[test]
fn el_informe_lista_hojas_vacias_y_rotas() {
    let i = &fijo().informe;
    assert_eq!(
        index::lineas_tablas(&i.tablas),
        [
            "  prensa18  leyenda.xlsx  Válvulas: 6 filas; Recambios: 11 filas; Apuntes: vacía",
            "  prensa18  puller/Otra.XLSX  Válvulas: 6 filas; Recambios: 11 filas; Apuntes: vacía",
        ]
    );
    assert_eq!(i.errores.len(), 1, "{:?}", i.errores);
    assert!(i.errores[0].0.ends_with("rota.xlsx"));
    assert_eq!(i.pdfs, 1);
}

#[test]
fn una_referencia_lleva_a_su_fila() {
    for q in ["Y77", "-y77", "Y77 subida", "prensa 18 Y77"] {
        assert_eq!(filas(q), ["Válvulas#4"], "{q}");
    }
    let b = buscar_con("Y77", Some("prensa18/leyenda.xlsx"), None);
    let r = &b.resultados[0];
    assert_eq!(
        texto(r),
        "Referencia: -Y77 · Descripción: Electroválvula de subida · Grupo: Grupo zafiro"
    );
    let marcado: Vec<&str> = r
        .fragmento
        .iter()
        .filter(|t| t.resaltado)
        .map(|t| t.texto.as_str())
        .collect();
    assert_eq!(marcado, ["-Y77"]);
    assert_eq!(
        search::cabecera(r),
        "prensa18 · leyenda.xlsx · hoja «Válvulas», fila 4 [tabla]"
    );
}

#[test]
fn acentos_numeros_fechas_y_combinadas() {
    assert_eq!(filas("detecteur presence"), ["Válvulas#8"]);
    assert_eq!(filas("B1.4"), ["Válvulas#8"]);
    assert_eq!(filas("4815"), ["Recambios#2"]);
    assert_eq!(filas("2.5"), ["Recambios#2"]);
    assert_eq!(filas("03/02/2025"), ["Recambios#2"]);
    // La celda combinada vale para sus dos filas
    assert_eq!(filas("zafiro"), ["Válvulas#4", "Válvulas#5"]);
    // Errata
    let b = buscar_con("rodamineto", None, None);
    assert_eq!(b.correcciones[0].buscada, "rodamiento");
    assert!(b.resultados[0].tabla.is_some());
}

#[test]
fn la_cabecera_acompana_pero_no_basta() {
    assert!(filas("descripción").is_empty());
    assert!(filas("recambios").is_empty());
    assert_eq!(filas("recambios 4815"), ["Recambios#2"]);
    assert_eq!(filas("referencia Y78"), ["Válvulas#5"]);
    // El nombre de la máquina tampoco da todas sus filas: solo el título, que
    // dice «prensa»
    assert_eq!(filas("prensa 18"), ["Válvulas#1"]);
}

#[test]
fn delante_de_los_esquemas_sin_taparlos() {
    // KM3 está en las tablas y en los planos
    let b = buscar_con("KM3", None, None);
    let n = b.resultados.iter().filter(|r| r.tabla.is_some()).count();
    assert_eq!(n, 2);
    assert!(b.resultados[..n].iter().all(|r| r.tabla.is_some()));
    assert!(b.resultados.len() > n);
    // También con un tipo elegido, como las notas
    let b = buscar_con("KM3", None, Some(Tipo::Electrico));
    assert!(b.resultados[0].tabla.is_some() && b.resultados.last().unwrap().tabla.is_none());
    // Si solo está en tablas, salen todas
    let b = buscar_con("esmeralda", None, None);
    assert_eq!(b.resultados.len(), 20);
    assert!(b.resultados.len() > MAX_FILAS);
}

#[test]
fn en_carpetas() {
    let b = buscar_con("Y77", Some("prensa18/puller"), None);
    assert_eq!(b.resultados.len(), 1);
    assert_eq!(b.resultados[0].archivo, "puller/Otra.XLSX");
    let c = search::contenido_carpeta(&fijo().indice, "prensa18")
        .unwrap()
        .unwrap();
    assert_eq!(c.subcarpetas[0].pdfs, 1);
    let t = &c.pdfs[0];
    assert_eq!(
        (t.nombre.as_str(), t.paginas, t.tabla),
        ("leyenda.xlsx", 17, true)
    );
}

/// La lupa de la tabla: todas las hojas del libro y nada de otros archivos.
#[test]
fn dentro_de_un_libro() {
    // Entera y por un trozo
    for q in ["electroválvula", "electrov"] {
        let b = buscar_con(q, Some("prensa18/leyenda.xlsx"), None);
        assert!(b.resultados.iter().all(|r| r.archivo == "leyenda.xlsx"));
        let mut f = filas(q);
        f.sort();
        assert_eq!(f, ["Recambios#2", "Válvulas#4", "Válvulas#5"], "{q}");
    }
    let b = buscar_con("electrov", Some("prensa18/leyenda.xlsx"), None);
    assert_eq!(b.parciales[0].encontradas, ["electrovalvula"]);
    assert_eq!(b.resultados[0].equivalentes, ["electrovalvula"]);
    // KM3 está también en los planos y en la copia del puller
    assert_eq!(filas("KM3"), ["Válvulas#6"]);
    assert!(filas("no-esta-99").is_empty());
}

#[test]
fn rutas_seguras() {
    let datos = fijo().datos.canonicalize().unwrap();
    assert!(web::resolver_tabla(&datos, "prensa18", "leyenda.xlsx").is_some());
    for (m, a) in [
        ("prensa18", "../../fuera.xlsx"),
        ("..", "fuera.xlsx"),
        ("prensa-15", "electrico.pdf"),
        ("prensa18", "no.xlsx"),
        ("", "prensa18/leyenda.xlsx"),
    ] {
        assert!(web::resolver_tabla(&datos, m, a).is_none(), "{m}/{a}");
    }
    assert!(tablas::leer(&datos.join("prensa18/rota.xlsx")).is_err());
}

// ---------- Web ----------

async fn pedir(uri: &str) -> (StatusCode, Vec<u8>) {
    let estado = web::Estado::new(&fijo().datos, &fijo().indice)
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
async fn web_de_tablas() {
    let (estado, cuerpo) = pedir("/tabla/prensa18/puller/Otra.XLSX").await;
    assert_eq!(estado, StatusCode::OK);
    let html = String::from_utf8_lossy(&cuerpo);
    assert!(html.contains("tabla.js") && html.contains("buscador.css"));
    assert!(html.contains("id=\"lupa\""));
    for ruta in ["/static/buscador.js", "/static/buscador.css"] {
        assert_eq!(pedir(ruta).await.0, StatusCode::OK, "{ruta}");
    }

    let v = json("/api/buscar?q=Y77&dentro=prensa18/leyenda.xlsx").await;
    assert_eq!(v["resultados"][0]["tabla"], "V\u{e1}lvulas");

    let base = "/api/tabla?maquina=prensa18&archivo=leyenda.xlsx";
    let v = json(&format!("{base}&q=prensa18%20subida")).await;
    assert_eq!(v["hojas"], serde_json::json!(["Válvulas", "Recambios"]));
    let filas = v["filas"].as_array().unwrap();
    let de = |n: u64| filas.iter().find(|f| f["n"] == n).unwrap();
    assert_eq!(de(3)["cabecera"], true);
    assert_eq!(de(4)["marcas"], serde_json::json!([1]));
    assert_eq!(de(5)["marcas"], serde_json::Value::Null);
    assert_eq!(de(5)["celdas"][2], "Grupo zafiro");

    let v = json(&format!("{base}&hoja=Recambios")).await;
    assert_eq!(v["hoja"], "Recambios");

    for (archivo, esperado) in [
        ("../../fuera.xlsx", StatusCode::NOT_FOUND),
        ("%2e%2e/%2e%2e/fuera.xlsx", StatusCode::NOT_FOUND),
        ("rota.xlsx", StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let uri = format!("/api/tabla?maquina=prensa18&archivo={archivo}");
        assert_eq!(pedir(&uri).await.0, esperado, "{archivo}");
    }
}
