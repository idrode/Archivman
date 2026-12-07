//! Servidor web y lector PDF. Fase 2.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;

use anyhow::Result;

/// Solo se escucha en local; se expone con `tailscale serve`, nunca con `funnel`.
const DIRECCION: Ipv4Addr = Ipv4Addr::LOCALHOST;

pub fn ejecutar(data: &Path, port: u16) -> Result<()> {
    let addr = SocketAddr::from((DIRECCION, port));
    tracing::warn!(
        "serve: sin implementar todavía (escucharía en {addr}, datos en {})",
        data.display()
    );
    Ok(())
}
