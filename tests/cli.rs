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
            // Sin ~/.config/archivman/hojas.txt del usuario: configuración por defecto
            .env("XDG_CONFIG_HOME", indice.join("sin-config"))
            // Caché de OCR propia del test, no la del usuario
            .env("XDG_CACHE_HOME", indice.with_file_name("cache"))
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
        assert!(informe.contains("221 páginas"), "{informe}");
        assert!(
            informe.contains("10 páginas con título, 5 de ellas listas"),
            "{informe}"
        );
        assert!(
            informe.contains("presse-07  schema.pdf  pág. 2"),
            "{informe}"
        );
        // Tipo de cada PDF con su motivo, y las fichas
        for linea in [
            "prensa-15  hidraulico.pdf  hidráulico  (nombre)",
            "presse-07  schema.pdf  eléctrico  (ficha)",
            "nave-norte  esquemas-nave.pdf  sin tipo  (el contenido no lo deja claro)",
            "prensa-15  3 alias, 2 notas",
        ] {
            assert!(informe.contains(linea), "falta «{linea}»:\n{informe}");
        }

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

        // Una cabecera por resultado: la nota de la ficha primero, luego páginas
        let o = archivman(&indice, &["search", "--limit", "2", "-KM3"]);
        let cabeceras: Vec<String> = texto(&o)
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with(' '))
            .map(str::to_string)
            .collect();
        assert_eq!(cabeceras.len(), 2, "{}", texto(&o));
        assert_eq!(
            cabeceras[0],
            "prensa-15 · ficha · nota 1 · Averías conocidas"
        );
        assert!(cabeceras[1].contains("pág."), "{}", texto(&o));

        let o = archivman(&indice, &["search", "prensa", "15"]);
        let primera = texto(&o).lines().next().unwrap_or_default().to_string();
        assert!(primera.contains("prensa-15"), "{primera}");

        let o = archivman(&indice, &["search", "KA97"]);
        assert!(
            texto(&o).contains("nave-norte · esquemas-nave.pdf · pág. 13"),
            "{}",
            texto(&o)
        );

        // Solo en una máquina, escrita de cualquier forma
        for args in [
            ["search", "--maquina", "prensa 15", "KM3"],
            ["search", "--maquina", "prensa15", "KM3"],
            ["search", "-m", "prensa-15", "KM3"],
        ] {
            let o = archivman(&indice, &args);
            let salida = texto(&o);
            assert!(o.status.success(), "{args:?}: {salida}");
            let lineas: Vec<&str> = salida.lines().filter(|l| l.contains("pág.")).collect();
            assert!(!lineas.is_empty(), "{args:?}: {salida}");
            assert!(
                lineas.iter().all(|l| l.starts_with("prensa-15 ·")),
                "{args:?}: {salida}"
            );
        }
        // Con título de hoja en el resultado
        let o = archivman(&indice, &["search", "KM8"]);
        let primera = texto(&o).lines().next().unwrap_or_default().to_string();
        assert_eq!(
            primera,
            "plegadora12 · esquema.pdf · pág. 2 · Motors [eléctrico]"
        );
        // Solo un tipo de plano (vale en francés)
        let o = archivman(&indice, &["search", "-t", "hydraulique", "Y12"]);
        let salida = texto(&o);
        let paginas: Vec<&str> = salida.lines().filter(|l| l.contains("pág.")).collect();
        assert_eq!(
            paginas,
            ["prensa-15 · hidraulico.pdf · pág. 2 [hidráulico]"],
            "{salida}"
        );
        let o = archivman(&indice, &["search", "-t", "plano", "Y12"]);
        assert!(!o.status.success());
        assert!(texto(&o).contains("hidráulico"), "{}", texto(&o));
        // Máquina por un alias de su ficha
        let o = archivman(&indice, &["search", "-m", "P15", "KM3"]);
        assert!(o.status.success(), "{}", texto(&o));
        assert!(
            texto(&o)
                .lines()
                .filter(|l| l.contains("pág."))
                .all(|l| l.starts_with("prensa-15"))
        );
        // Errata: avisa y busca la buena
        let o = archivman(&indice, &["search", "cilimdro"]);
        let salida = texto(&o);
        assert!(
            salida.starts_with("Sin «cilimdro»; resultados para «cilindro»."),
            "{salida}"
        );
        assert!(salida.contains("pág."), "{salida}");
        // Máquina que no existe: error con la lista
        let o = archivman(&indice, &["search", "--maquina", "torno", "KM3"]);
        assert!(!o.status.success());
        assert!(texto(&o).contains("plegadora12"), "{}", texto(&o));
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
