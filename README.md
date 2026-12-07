# archivman

Servidor personal para buscar y leer PDFs de máquinas (esquemas eléctricos e
hidráulicos) desde el móvil durante una avería. Prototipo de un solo usuario.

> Estado: Fase 0 (esqueleto). Ver [ROADMAP.md](ROADMAP.md).

## Requisitos (Gentoo)

- Rust estable (`cargo`)
- `pdftotext`, de poppler con utilidades:

  ```sh
  echo "app-text/poppler utils" | sudo tee /etc/portage/package.use/poppler
  sudo emerge --ask app-text/poppler
  ```

## Carpeta de datos

Vive fuera del repo (por defecto `~/archivman-data`, se cambia con `--data`).
Cada subcarpeta es una máquina:

    archivman-data/
      prensa-15/
        electrico.pdf
        hidraulico.pdf
        ficha.md        # opcional: alias, notas, averías conocidas

El índice se puede borrar y regenerar siempre. Nunca subas PDFs reales ni el
índice a git.

## Uso

```sh
cargo build --release
archivman index                    # indexa la carpeta de datos
archivman search "prensa 15"       # busca desde la terminal
archivman serve --port 8080        # servidor web en 127.0.0.1
archivman --data ruta/otra index   # otra carpeta de datos
```

## Seguridad

`serve` escucha solo en `127.0.0.1`. Para verlo desde el móvil se expone con
`tailscale serve`. **Nunca** `tailscale funnel` ni `0.0.0.0`.

## Desarrollo

Los PDFs de prueba son inventados y están en `tests/fixtures/data/`. Se
regeneran con:

```sh
python3 tests/fixtures/generar.py
```

Antes de cerrar cada fase: `cargo fmt`, `cargo clippy`, `cargo test`.
