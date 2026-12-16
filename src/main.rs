//! archivman: buscar y leer PDFs de máquinas desde el móvil.

use std::path::PathBuf;

use anyhow::Result;
use archivman::{index, search, web};
use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    version,
    about = "Buscador personal de esquemas eléctricos e hidráulicos"
)]
struct Cli {
    /// Carpeta de datos: una subcarpeta por máquina con sus PDFs
    #[arg(long, global = true, default_value_os_t = carpeta_datos_por_defecto())]
    data: PathBuf,

    /// Carpeta del índice (se puede borrar y regenerar siempre)
    #[arg(long, global = true, default_value_os_t = index::carpeta_por_defecto())]
    index: PathBuf,

    #[command(subcommand)]
    orden: Orden,
}

#[derive(Subcommand)]
enum Orden {
    /// Indexa (o regenera) el índice a partir de los PDFs. Las páginas
    /// escaneadas se leen con OCR (tesseract) si está instalado
    Index {
        /// No leer las páginas escaneadas con OCR (más rápido)
        #[arg(long)]
        sin_ocr: bool,
    },
    /// Busca en el índice desde la terminal
    #[command(
        after_help = "Ejemplos:\n  archivman search prensa 15\n  archivman search -KM3\n  \
                            archivman search --limit 30 X1:15\n  \
                            archivman search --maquina prensa15 11M0\n  \
                            archivman search -c prensa15/puller Y12\n  \
                            archivman search -t hidraulico bomba\n\n\
                            Las opciones van antes de la consulta: todo lo que va detrás \
                            se busca tal cual."
    )]
    Search {
        /// Número máximo de resultados
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Buscar solo en esta máquina (carpeta). Da igual prensa15, prensa-15
        /// o "prensa 15"
        #[arg(long, short)]
        maquina: Option<String>,
        /// Buscar solo dentro de una carpeta, con sus subcarpetas, o de un
        /// PDF: prensa15/puller, prensa15/puller/variadores/manual.pdf
        #[arg(long, short, conflicts_with = "maquina")]
        carpeta: Option<String>,
        /// Buscar solo en planos de este tipo: eléctrico, hidráulico,
        /// neumático o manual (vale sin acentos, abreviado, en francés o en italiano)
        #[arg(long, short)]
        tipo: Option<String>,
        /// Texto a buscar, por ejemplo prensa 15, -KM3 o X1:15 (sin comillas)
        #[arg(
            required = true,
            num_args = 1..,
            trailing_var_arg = true,
            allow_hyphen_values = true
        )]
        consulta: Vec<String>,
    },
    /// Arranca el servidor web (solo en 127.0.0.1)
    Serve {
        /// Puerto local
        #[arg(long, default_value_t = 8080)]
        port: u16,
    },
}

fn carpeta_datos_por_defecto() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("archivman-data")
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    match cli.orden {
        Orden::Index { sin_ocr } => index::ejecutar(&cli.data, &cli.index, !sin_ocr),
        Orden::Search {
            limit,
            maquina,
            carpeta,
            tipo,
            consulta,
        } => search::ejecutar(
            &cli.index,
            &consulta.join(" "),
            maquina.as_deref(),
            carpeta.as_deref(),
            tipo.as_deref(),
            limit,
        ),
        Orden::Serve { port } => web::ejecutar(&cli.data, &cli.index, port),
    }
}
