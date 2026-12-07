use std::process::Command;

#[test]
fn help_muestra_los_tres_subcomandos() {
    let salida = Command::new(env!("CARGO_BIN_EXE_archivman"))
        .arg("--help")
        .output()
        .expect("no se pudo ejecutar archivman");
    assert!(salida.status.success());
    let texto = String::from_utf8_lossy(&salida.stdout);
    for orden in ["index", "search", "serve"] {
        assert!(texto.contains(orden), "falta `{orden}` en --help:\n{texto}");
    }
}

#[test]
fn hay_pdfs_de_prueba() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/data");
    for pdf in [
        "prensa-15/electrico.pdf",
        "prensa-15/hidraulico.pdf",
        "presse-07/schema.pdf",
    ] {
        let bytes = std::fs::read(format!("{base}/{pdf}")).expect(pdf);
        assert!(bytes.starts_with(b"%PDF-"), "{pdf} no parece un PDF");
    }
}
