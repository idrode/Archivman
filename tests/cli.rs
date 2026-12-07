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

/// Indexa los fixtures con el binario y busca desde la terminal.
mod terminal {
    use std::path::Path;
    use std::process::{Command, Output};

    fn archivman(indice: &Path, args: &[&str]) -> Output {
        let datos = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/data");
        Command::new(env!("CARGO_BIN_EXE_archivman"))
            .arg("--data")
            .arg(datos)
            .arg("--index")
            .arg(indice)
            .args(args)
            .output()
            .expect("no se pudo ejecutar archivman")
    }

    fn texto(o: &Output) -> String {
        format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    }

    #[test]
    fn index_y_search_desde_la_terminal() {
        let tmp = tempfile::tempdir().unwrap();
        let indice = tmp.path().join("indice");

        let o = archivman(&indice, &["index"]);
        assert!(o.status.success(), "{}", texto(&o));
        let informe = texto(&o);
        assert!(informe.contains("210 páginas"), "{informe}");
        assert!(
            informe.contains("presse-07  schema.pdf  pág. 2"),
            "{informe}"
        );

        // Sin comillas ni `--`: -KM3, X1:15 y =A1+P2-KM3 no son opciones
        for consulta in [
            &["-KM3"][..],
            &["X1:15"],
            &["=A1+P2-KM3"],
            &["%Q1.2"],
            &["prensa", "15"],
        ] {
            let mut args = vec!["search"];
            args.extend_from_slice(consulta);
            let o = archivman(&indice, &args);
            let salida = texto(&o);
            assert!(o.status.success(), "{consulta:?}: {salida}");
            assert!(salida.contains("pág."), "{consulta:?}: {salida}");
        }

        let o = archivman(&indice, &["search", "--limit", "2", "-KM3"]);
        assert_eq!(texto(&o).matches("pág.").count(), 2, "{}", texto(&o));

        let o = archivman(&indice, &["search", "prensa", "15"]);
        let primera = texto(&o).lines().next().unwrap_or_default().to_string();
        assert!(primera.contains("prensa-15"), "{primera}");

        let o = archivman(&indice, &["search", "KA97"]);
        assert!(
            texto(&o).contains("nave-norte · esquemas-nave.pdf · pág. 13"),
            "{}",
            texto(&o)
        );
    }

    #[test]
    fn search_help_sigue_funcionando() {
        let tmp = tempfile::tempdir().unwrap();
        let o = archivman(tmp.path(), &["search", "--help"]);
        assert!(o.status.success());
        assert!(texto(&o).contains("Usage"));
    }

    #[test]
    fn index_no_borra_una_carpeta_ajena() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("importante.txt"), "no borrar").unwrap();
        let o = archivman(tmp.path(), &["index"]);
        assert!(!o.status.success());
        assert!(tmp.path().join("importante.txt").exists());
    }
}
