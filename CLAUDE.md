# archivman

Servidor personal en Rust para buscar y leer PDFs de máquinas y procesos
(esquemas eléctricos e hidráulicos) desde el móvil durante una avería.
Prototipo de un solo usuario. Responde en español.

## Entorno
- Portátil Gentoo x86_64 (i7, 12 GB RAM). Acceso desde el móvil por Tailscale.
- Extracción de texto: `pdftotext` (poppler con utilidades), como subproceso.

## Stack
- Rust estable, un solo binario con subcomandos: `index`, `search`, `serve`
- CLI: clap. Errores: anyhow. Logs: tracing
- Búsqueda: tantivy (0.26 o posterior). Web: axum + tokio
- Frontend: HTML/CSS/JS sencillo, sin framework ni npm en el build
- Lector: PDF.js precompilado, servido en local (sin CDN)
- Añade dependencias con `cargo add`; no escribas versiones de memoria

## Datos
Viven FUERA del repo, en la ruta de `--data` (por defecto `~/archivman-data`):

    archivman-data/
      prensa-15/
        electrico.pdf
        hidraulico.pdf
        ficha.md        # opcional: alias, notas, averías conocidas

- La carpeta es la máquina. El índice se puede borrar y regenerar siempre.
- Los documentos son de la empresa: NO abras, leas ni copies nada de
  `~/archivman-data`. Desarrolla y prueba con PDFs inventados en `tests/fixtures/`.
- Nunca subas PDFs reales ni el índice a git.

## Diseño de la búsqueda
- Un documento del índice = una página de un PDF
  (máquina, archivo, número de página, texto).
- Sin distinguir mayúsculas ni acentos (español y francés).
- Las referencias (`-KM3`, `Y12`, `Q1.2`, `15`) deben poder encontrarse
  enteras. Cubre esto con tests.
- `prensa 15` debe encontrar la carpeta `prensa-15`.
- Resultado: máquina, archivo, página y fragmento de contexto.
- Las páginas sin texto (escaneadas) se listan al indexar; no se ignoran en silencio.

## Seguridad
- `serve` escucha en `127.0.0.1`. Se expone solo con `tailscale serve`.
- Nunca `tailscale funnel` ni `0.0.0.0`.
- Solo servir archivos que estén dentro de la carpeta de datos.

## Forma de trabajar
- Sigue ROADMAP.md, una fase cada vez. Para al terminar cada una.
- Antes de programar, enseña el plan y espera confirmación.
- Antes de cerrar una fase: `cargo fmt`, `cargo clippy`, `cargo test`.
- Si necesitas instalar algo con `emerge`, dime el comando; no lo ejecutes.

