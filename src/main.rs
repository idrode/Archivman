//! archivman: buscar y leer PDFs de máquinas desde el móvil.

mod extract;
mod index;
mod search;
mod web;

use std::path::PathBuf;

use anyhow::Result;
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

    #[command(subcommand)]
    orden: Orden,
}

#[derive(Subcommand)]
enum Orden {
    /// Indexa (o regenera) el índice a partir de los PDFs
    Index,
    /// Busca en el índice desde la terminal
    Search {
        /// Texto a buscar, por ejemplo "prensa 15" o "-KM3"
        consulta: String,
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
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    match cli.orden {
        Orden::Index => index::ejecutar(&cli.data),
        Orden::Search { consulta } => search::ejecutar(&cli.data, &consulta),
        Orden::Serve { port } => web::ejecutar(&cli.data, port),
    }
}
