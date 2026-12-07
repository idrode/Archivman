# archivman

Servidor personal para buscar y leer PDFs de máquinas (esquemas eléctricos e
hidráulicos) desde el móvil durante una avería. Prototipo de un solo usuario.

> Estado: Fase 2 (web y lector). Ver [ROADMAP.md](ROADMAP.md).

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
archivman serve --port 8080        # servidor web en 127.0.0.1
```

Sin PDFs reales, prueba con los esquemas inventados de `ejemplos/`:
`archivman --data ejemplos index && archivman --data ejemplos serve`.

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

## Web y lector

- `/`: caja de búsqueda grande, busca mientras escribes; la consulta queda en
  la URL, así que "atrás" vuelve a los resultados.
- Al tocar un resultado se abre PDF.js (local, sin CDN) en esa página, ajustado
  al ancho, con lo buscado resaltado (palabra completa: `X1:15` no marca `X1:150`).
- Los PDFs se sirven con peticiones por rangos (esquemas pesados).
- La web y PDF.js van dentro del binario (`web/`, incrustado al compilar).
  PDF.js se actualiza con `scripts/descargar-pdfjs.sh` (versión y sha256 fijos).

## Arranque automático (systemd, servicio de usuario)

```sh
cargo install --path . --locked
cp contrib/archivman.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now archivman
```

Para que arranque sin iniciar sesión y no se suspenda al cerrar la tapa (root):

```sh
sudo loginctl enable-linger $USER
sudo mkdir -p /etc/systemd/logind.conf.d
printf '[Login]\nHandleLidSwitch=ignore\nHandleLidSwitchExternalPower=ignore\nHandleLidSwitchDocked=ignore\n' \
  | sudo tee /etc/systemd/logind.conf.d/archivman-tapa.conf
sudo systemctl kill -s HUP systemd-logind
```

El servicio usa `ejemplos/` como datos mientras no haya PDFs reales; cámbialo
en `ARCHIVMAN_DATA` dentro del `.service`. Regenera el índice al arrancar.

## Seguridad

- `serve` escucha solo en `127.0.0.1`. Para verlo desde el móvil:
  `sudo tailscale serve --bg 8080`. **Nunca** `tailscale funnel` ni `0.0.0.0`.
- Solo se sirven PDFs que, resueltos de verdad (sin `..` ni enlaces
  simbólicos), están dentro de la carpeta de datos.
- Solo se aceptan peticiones con Host local o de la tailnet (`*.ts.net`).

## Desarrollo

Los PDFs de prueba son inventados y están en `tests/fixtures/data/`, entre ellos
uno de 200 páginas con cinco máquinas en español y francés. `esperado.tsv` dice
en qué página está cada referencia y lo usan los tests. Se regeneran con:

```sh
python3 tests/fixtures/generar.py
```

`ejemplos/` tiene esquemas inventados con aspecto de plano real (A3, cajetín,
símbolos, referencias cruzadas): `python3 ejemplos/generar.py`.

Antes de cerrar cada fase: `cargo fmt`, `cargo clippy`, `cargo test`.
