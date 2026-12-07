# archivman

Servidor personal para buscar y leer PDFs de máquinas (esquemas eléctricos e
hidráulicos) desde el móvil durante una avería. Prototipo de un solo usuario.

> Estado: Fase 1 (indexar y buscar en terminal). Ver [ROADMAP.md](ROADMAP.md).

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
archivman index                    # (re)crea el índice e informa de páginas sin texto
archivman search prensa 15         # sin comillas
archivman search -KM3              # las referencias no son opciones
archivman search --limit 30 X1:15  # las opciones van ANTES de la consulta
archivman --data otra/ruta index   # otra carpeta de datos
archivman serve --port 8080        # servidor web en 127.0.0.1 (fase 2)
```

El índice vive en `~/.cache/archivman/indice` (se cambia con `--index`). Se
borra y se regenera entero en cada `index`; solo se borra una carpeta vacía o
que ya sea un índice.

### Cómo se busca

- Un resultado es una página: máquina (carpeta), archivo, página y fragmento.
- Sin distinguir mayúsculas ni acentos: `electrovalvula` = `Electroválvula`.
- Todas las palabras deben aparecer (en el texto o en el nombre de la carpeta);
  las páginas donde aparecen juntas y en orden salen antes.
- Nada se interpreta como sintaxis: `-KM3`, `X1:15` o `texto:Y12` se buscan tal cual.

| En el PDF | Se encuentra con | Nunca con |
|---|---|---|
| `-KM3` | `KM3`, `-KM3` | `KM30` |
| `X1:15` | `X1:15`, `X1` | `15`, `X1:150` |
| `-KM3:A1` | `KM3:A1`, `KM3` | `A1` |
| `=A1+P2-KM3` | entera, `+P2-KM3`, `KM3`, `=A1`… | `A1`, `P2` |
| `%Q1.2` | `%Q1.2`, `Q1.2` | `Q1.20` |
| `prensa-15` | `prensa-15`, `prensa 15` | `prensa 5` |

## Seguridad

`serve` escucha solo en `127.0.0.1`. Para verlo desde el móvil se expone con
`tailscale serve`. **Nunca** `tailscale funnel` ni `0.0.0.0`.

## Desarrollo

Los PDFs de prueba son inventados y están en `tests/fixtures/data/`, entre ellos
uno de 200 páginas con cinco máquinas en español y francés. `esperado.tsv` dice
en qué página está cada referencia y lo usan los tests. Se regeneran con:

```sh
python3 tests/fixtures/generar.py
```

Antes de cerrar cada fase: `cargo fmt`, `cargo clippy`, `cargo test`.
