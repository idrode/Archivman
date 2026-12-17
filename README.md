# archivman

Servidor personal para buscar y leer PDFs de máquinas (esquemas eléctricos e
hidráulicos) desde el móvil durante una avería. Prototipo de un solo usuario.

> Estado: Fase 4. Ver [ROADMAP.md](ROADMAP.md).

## Requisitos (Gentoo)

- Rust estable (`cargo`)
- `pdftotext`, de poppler con utilidades:

  ```sh
  echo "app-text/poppler utils" | sudo tee /etc/portage/package.use/poppler
  sudo emerge --ask app-text/poppler
  ```

- Opcional, para buscar en PDFs escaneados (fotocopias): `tesseract` con inglés

  ```sh
  echo "app-text/tessdata_best L10N: es fr it en" | sudo tee /etc/portage/package.use/tesseract
  sudo emerge --ask app-text/tesseract app-text/tessdata_best
  ```

## Carpeta de datos

Vive fuera del repo (por defecto `~/archivman-data`, se cambia con `--data`).
Cada subcarpeta es una máquina:

    archivman-data/
      prensa-15/
        electrico.pdf
        hidraulico.pdf
        leyenda.xlsx    # opcional: tablas de Excel o LibreOffice
        ficha.md        # opcional: alias, notas, averías conocidas
        lectura/        # opcional: documentos de funcionamiento
          funcionamiento.pdf
          seguridades.pdf

El índice se puede borrar y regenerar siempre. Nunca subas PDFs reales ni el
índice a git.

## Uso

```sh
cargo build --release
archivman index                    # (re)crea el índice, con OCR de las escaneadas
archivman index --sin-ocr          # sin OCR (rápido)
archivman search prensa 15         # sin comillas
archivman search -KM3              # las referencias no son opciones
archivman search --limit 30 X1:15  # las opciones van ANTES de la consulta
archivman search -m prensa15 11M0  # solo en una máquina (prensa15, prensa-15, "prensa 15" o un alias)
archivman search -c prensa15/puller Y12  # solo en una carpeta (con sus subcarpetas) o en un PDF
archivman search -t hidraulico bomba  # solo un tipo de plano (eléctrico, hidráulico, neumático, manual)
archivman --data otra/ruta index   # otra carpeta de datos
archivman serve --port 8080        # servidor web en 127.0.0.1
```

Sin PDFs reales, prueba con los esquemas inventados de `ejemplos/`:
`archivman --data ejemplos index && archivman --data ejemplos serve`.

El índice vive en `~/.cache/archivman/indice` (se cambia con `--index`). Se
borra y se regenera entero en cada `index`; solo se borra una carpeta vacía o
que ya sea un índice.

### Cómo se busca

- Un resultado es una página (máquina, archivo, página y fragmento), una fila
  de una hoja de cálculo o una nota de la ficha de la máquina.
- Sin distinguir mayúsculas ni acentos: `electrovalvula` = `Electroválvula`.
- Todas las palabras deben aparecer (en el texto o en el nombre de la carpeta);
  las páginas donde aparecen juntas y en orden salen antes.
- Nada se interpreta como sintaxis: `-KM3`, `X1:15` o `texto:Y12` se buscan tal cual.
- Con una máquina elegida (`-m` en la terminal, selector en la web) solo salen
  sus páginas. Da igual escribirla junta, separada, con guion o con un alias
  de su ficha.
- Con un tipo elegido (`-t` en la terminal, segundo selector en la web) solo
  salen los PDFs de ese tipo. Cada resultado lleva su tipo (`[eléctrico]`).
- Las notas de la ficha (averías conocidas…) salen antes que las páginas si lo
  buscado está en la propia nota. Salen aunque se haya elegido un tipo.
- Sinónimos en español, francés, inglés e italiano: `bomba` encuentra también
  `pump`, `pompe` y `pompa`. En el lector se
  resalta lo que se encontró de verdad (`pump`). Nunca en referencias.
- **Por trozos**: hay resultados desde el principio y se afinan al seguir
  escribiendo: `11` → `11Q` → `11QM` → `11QM0`. Lo que sale entero en los planos se
  busca exacto; si no, se busca lo que lo contiene y se enseña para elegir:
  - `KM3` encuentra `11KM3` y `12KM3` (con el número de hoja delante), no
    `12KM30`; `KM`, todos los contactores; `bom`, `bomba`.
  - `KA1` encuentra `13KA12` si no hay ningún `KA1` completo.
  - `M3` no encuentra `KM3` (es otro aparato). Un número solo que no sale como
    tal encuentra las referencias que empiezan por él (`11` → `11KM3`), nunca
    un borne (`X1:11`).
  - «Entero» se mira donde se busca: la máquina, la carpeta, el PDF o el tipo
    elegidos. Que otra máquina tenga un `KM3` no tapa los `11KM3` de esta, ni
    tampoco el de ejemplo de un manual.
- Erratas: si una palabra no sale en ningún plano, se busca la más parecida y
  se avisa: «Sin «cilimdro»; resultados para «cilindro»». Solo palabras de
  letras de 5 o más: 1 letra mal con 5 a 7 letras, 2 con 8 o más. Nunca en
  referencias (`KM33` no se convierte en `KM3`).

### Tipo de cada PDF

`index` pone a cada PDF un tipo (eléctrico, hidráulico, neumático o manual)
y el informe dice cuál y por qué:

1. Lo que diga la ficha: `Tipo hidraulico.pdf: hidráulico`.
2. Si no, el nombre del archivo (`electrico.pdf`, `Schéma hydraulique.pdf`,
   `schema idraulico.pdf`).
3. Si no, la carpeta, solo para los manuales: los nombres que empiezan por
   `variador`, `manual`, `notice`, `inverter`…
4. Si no, el contenido: frases como «esquema eléctrico», «schéma hydraulique»
   o «schema elettrico» y palabras típicas (contactor, bomba, vérin, pompa…).

Vale en español, francés, inglés e italiano.

Si nada lo deja claro (por ejemplo, un PDF que mezcla hojas eléctricas e
hidráulicas), se queda sin tipo: sale cuando no hay tipo elegido. Si el tipo
está mal, se corrige en la ficha y se vuelve a indexar.

### Ficha de la máquina (`ficha.md`)

Opcional, en la carpeta de la máquina:

```markdown
# Prensa 15
Alias: prensa quince, P15, presse 15
Tipo planos-2019.pdf: hidráulico

## Averías conocidas
- No baja el cilindro: revisar electroválvula Y12 y bobina de -KM3.
- Salta el guardamotor -Q2 en arranque: comprobar consumo del motor -M1.
  (las líneas con sangría siguen el punto anterior)
```

- `Alias:` (separados por comas): la máquina se encuentra y se elige también
  por esos nombres; salen junto a la carpeta en el selector de la web.
- `Tipo <archivo>: <tipo>`: el tipo de ese PDF (vale `eléctrico`,
  `électrique`, `elettrico`, `hidraulico`, `manual`…). Si no se entiende o el PDF no
  existe, el informe de `index` lo avisa.
- Cada punto de lista (`-`, `*` o `+`) es un resultado propio, con el título
  de su sección. Al tocarlo se abre la ficha entera (`/ficha/<máquina>`) con
  esa nota marcada.
- Tras cambiar la ficha hay que volver a ejecutar `archivman index`.

### Sinónimos

Están en [`config/sinonimos.txt`](config/sinonimos.txt): un grupo por línea,
separado por comas (`bomba, pompe, pump`). Para cambiarlos, cópialo a
`~/.config/archivman/sinonimos.txt` y edítalo. Se aplican al buscar, así que
no hace falta volver a indexar; basta con reiniciar el servidor
(`systemctl --user restart archivman`). Solo palabras sueltas de letras: una
línea con cifras o símbolos da error al arrancar.

### PDFs escaneados (OCR)

Si `tesseract` está instalado, `index` lee con OCR las páginas que no tienen
texto (fotocopias y escaneos). Los PDFs no se tocan.

- Cada página se lee dos veces: tal cual y girada 90°, para las etiquetas en
  vertical. Idioma: inglés (en los esquemas va mejor y es el doble de rápido;
  los acentos no importan al buscar).
- Es lento la primera vez: alrededor de 1 minuto de CPU por página, con
  varias páginas a la vez. Lo leído se guarda en `~/.cache/archivman/ocr`, así
  que al volver a indexar solo se leen los PDFs nuevos o cambiados. Esa caché
  se puede borrar cuando se quiera.
- Los resultados de páginas escaneadas llevan la marca **OCR**: el texto
  puede tener errores (`O`/`0`, `I`/`1`), así que si no sale, puede estar.
- En el lector, lo buscado se marca con un recuadro sobre la imagen (también
  las palabras en vertical): el OCR guarda dónde está cada palabra. Lo que el
  OCR leyó mal no se puede marcar.
- El índice nuevo se construye aparte y sustituye al viejo solo al terminar:
  si se corta a medias, el anterior sigue funcionando.

### Títulos de hoja y listas

Al indexar se saca el título de cada hoja del cajetín (en EPLAN, «Page
Denomination : Motors») y se enseña en cada resultado (`pág. 17 · Motors`).

- Las palabras que están en el título pesan más: `rexroth` lleva antes a la
  hoja «Rexroth Pump Control Unit» que a las que solo lo nombran.
- Las hojas de lista o índice (contenido, interconexión, cables, bornes, lista
  de piezas) se encuentran igual, pero salen detrás de los esquemas: `11M0`
  lleva primero a la hoja del motor, no a las listas de cables que lo repiten.

Las etiquetas del cajetín y las palabras de lista están en
[`config/hojas.txt`](config/hojas.txt). Para cambiarlas, cópialo a
`~/.config/archivman/hojas.txt`, edítalo y vuelve a ejecutar `archivman index`.
El informe de `index` dice cuántas hojas tienen título y cuántas son listas.

Referencias enteras (lo que no sale entero se busca [por trozos](#cómo-se-busca)):

| En el PDF | Se encuentra con | No es lo mismo que |
|---|---|---|
| `-KM3` | `KM3`, `-KM3` | `KM30` |
| `X1:15` | `X1:15`, `X1` | `15`, `X1:150` |
| `-KM3:A1` | `KM3:A1`, `KM3` | `A1` |
| `=A1+P2-KM3` | entera, `+P2-KM3`, `KM3`, `=A1`… | `A1`, `P2` |
| `%Q1.2` | `%Q1.2`, `Q1.2` | `Q1.20` |
| `I:13.1/11` (Allen-Bradley) | entera, `I:13.1`, `I:13`, `I:` | `I`, `13.1/11`, `I:13.10` |
| `I:2.1/A+` (canal con letras) | `I:2.1/A`, `I:2.1`, `I:2`, `I:` | `I:20`, `A` |
| carpeta `prensa-15` o `prensa15` | `prensa-15`, `prensa 15`, `prensa15` | `prensa 5` |

### Referencias cruzadas

Una marca `/4.2` o `//127.05` dice «esto sigue en la hoja 127, columna 5».
`index` las lee con su posición en la hoja (`pdftotext -bbox`; en páginas
escaneadas, con las cajas del OCR) y las convierte en saltos:

- **La hoja es la del cajetín**, no la página del PDF (delante suele haber
  portada e índices). Se lee el número junto a «Page» (o «Hoja», «Folio»,
  «Blatt»…) abajo a la derecha, al lado o debajo. Las etiquetas están en la
  sección `[numero]` de [`config/hojas.txt`](config/hojas.txt). Si en un PDF no
  se lee ninguna, sus marcas no llevan a ninguna parte (el informe lo dice).
- **Cada marca va con su referencia**:
  1. la de su izquierda en la misma línea (`I:5.2- //127.05`, también pegada:
     `I:5.4-//13.08`);
  2. si no, el aparato de encima (`-KM1` con `/4.2` debajo);
  3. en tablas con columna de hoja (bornes, componentes), la primera de la fila;
  4. en la tabla de contactos bajo una bobina (`13-14 NA /4.2`), la bobina,
     aunque la tabla sea larga (los bornes `A1`/`A2` no cuentan).

  Una marca sin referencia cerca lleva igualmente a su hoja.
- **Al buscar una referencia sale primero su hoja principal**: la que más
  hojas distintas apuntan (`KM1` lleva a la bobina, a la que apuntan todos
  sus contactos; las que solo la nombran van detrás).
- **En los resultados**, cada página lleva sus saltos de lo buscado
  (`I:5.2 → hoja 13`) y su número de hoja (`pág. 6 · hoja 13`). En la
  terminal: `I:5.2 → hoja 13, col. 5 (pág. 6)`.
- **En el lector**, las marcas van en azul y se pueden tocar: llevan a esa
  hoja y resaltan allí la referencia. **↩** en la barra vuelve a donde
  estabas, paso a paso (de la tarjeta al sensor, a otra hoja, ↩ ↩). Las que
  llevan a una hoja que no está en el PDF van en gris y lo avisan.

El informe de `index` dice, por PDF, cuántas marcas hay, cuántas llevan a una
página, cuántas no tienen referencia y en cuántas páginas se ha leído el
número de hoja. Con `RUST_LOG=archivman=debug` lista dónde está cada marca sin
referencia.

Por ahora solo dentro del mismo PDF: una marca del hidráulico que apunta al
eléctrico (`-Y12 eléctrico /6.2`) sale como «no está en este PDF».

### Subcarpetas

Una máquina se puede repartir en subcarpetas, con los nombres y los niveles
que hagan falta, sin configurar nada:

    prensa15/
      ficha.md
      estiradora/
        electrico.pdf
      puller/
        electrico.pdf
        variadores/
          manual-variador.pdf

- El nombre de la subcarpeta se busca como el de la máquina: `puller Y12`
  encuentra Y12 en los planos del puller aunque la hoja no diga «puller».
- **Carpetas** (botón de la búsqueda, o `/carpeta/prensa15/puller`): se entra en
  cada carpeta y al tocar un PDF se abre entero desde la página 1. La caja de
  arriba busca solo en esa carpeta y las que tiene dentro.
- **Lupa del lector**: busca dentro del PDF abierto y da la lista de páginas.
  Vale también en los escaneados con OCR.
- Las dos siguen las reglas de la búsqueda general: referencias, trozos,
  acentos, sinónimos y erratas.
- Los **manuales** (tipo manual) salen detrás de los esquemas, para no taparlos.
- `ficha.md` es una por máquina, en su carpeta. Si dos PDFs se llaman igual,
  el tipo se pone con la ruta: `Tipo puller/electrico.pdf: hidráulico`.

### Documentos de funcionamiento (`lectura/`)

Los PDFs de una subcarpeta `lectura/` (o `lecturas/`), de la máquina o de una de sus
partes (`puller/lectura/`), explican el funcionamiento, las seguridades… No son
esquemas: no llevan tipo ni referencias cruzadas, y en la búsqueda general
**solo se encuentran por los elementos**: referencias con letra, como `Y12`,
`-KM3`, `S1`, `Q1.2` o `%I0.0`. Las palabras (`presión`) y los números solos
(`15`) no los sacan, salvo buscando dentro de esa carpeta o de ese PDF.

- Salen como tarjetas **📖 Funcionamiento** (raya verde), como mucho 3, detrás
  de las notas de la ficha y delante de los esquemas. Al tocarlas se abre el
  PDF en esa página.
- Las otras palabras de la consulta sirven para elegir la máquina
  (`prensa 15 Y12`) y, si no nombran ninguna, no cuentan (`Y12 bobina`).
- Para leerlos sin buscar: elige la máquina en el selector y toca
  **📖 Funcionamiento**, o entra desde su ficha (`/lectura/<máquina>`).
- `index` los lista aparte; en la terminal, `search` los marca con
  `[funcionamiento]`.

### Hojas de cálculo

Los `.xlsx`, `.xlsm`, `.xlsb`, `.xls` y `.ods` de una máquina, en cualquiera de
sus carpetas, se indexan con `calamine` (sin programas externos). Cada fila es
un resultado: `Y12` lleva a la fila de Y12, no a la tabla entera.

- El resultado lleva la cabecera de cada columna (`Referencia: Y12 ·
  Descripción: …`). La cabecera es la primera fila de varias celdas sin cifras
  que tiene debajo alguna columna con cifras (referencias, planos); si no está
  claro, todas las filas cuentan como datos.
- Las palabras de la cabecera y el nombre de la hoja valen para afinar
  (`válvulas Y12`), pero solas no dan resultados.
- Salen detrás de las notas y delante de lo demás: como mucho 3, para no tapar
  los esquemas, o todas si lo buscado solo está en tablas. Salen aunque se haya
  elegido un tipo, como las notas.
- Al tocarlas se abre la tabla (`/tabla/<máquina>/<archivo>`) en su fila, con
  lo buscado marcado; **◀ / ▶** van a las demás filas que lo tienen. También se
  abren desde **Carpetas**.
- **Lupa de la tabla**: como la del lector, pero busca en todas las hojas del
  archivo. Al tocar una fila se va a ella, aunque esté en otra hoja; **↩**
  vuelve a donde estabas y **← Buscar**, a la búsqueda de la que venías.
- De las fórmulas se lee el último valor guardado. Las celdas combinadas hacia
  abajo valen para todas sus filas (en `.xlsx` y `.xls`). Las hojas ocultas
  también se indexan.
- `index` lista las hojas y filas de cada archivo, y los que no se pueden leer
  (dañados o con contraseña).

## Web y lector

- `/`: caja de búsqueda grande, busca mientras escribes; la consulta queda en
  la URL, así que "atrás" vuelve a los resultados.
- Debajo, el selector de máquina (se recuerda en el móvil hasta que lo cambies
  a «Todas las máquinas») y el de tipo de plano (solo para esa búsqueda).
- Las notas de la ficha salen arriba, con una raya azul a la izquierda; al
  tocarlas se abre la ficha entera.
- Al tocar un resultado se abre PDF.js (local, sin CDN) en esa página, ajustado
  al ancho, con lo buscado resaltado (palabra completa: `X1:15` no marca `X1:150`).
- Barra fija abajo: **← Buscar** vuelve a los resultados; **◀ / ▶** van a la
  coincidencia anterior o siguiente (también en páginas escaneadas), con contador;
  **↩** vuelve de un salto por referencia cruzada.
- Las referencias cruzadas (`//127.05`) se pueden tocar: ver arriba.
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
en `ARCHIVMAN_DATA` dentro del `.service`. Al arrancar, la web se pone en
marcha enseguida con el índice que haya y se regenera el índice detrás
(con OCR puede tardar); el nuevo entra solo al terminar.

## Seguridad

- `serve` escucha solo en `127.0.0.1`. Para verlo desde el móvil:
  `sudo tailscale serve --bg 8080`. **Nunca** `tailscale funnel` ni `0.0.0.0`.
- Solo se sirven PDFs y `ficha.md` que, resueltos de verdad (sin `..` ni
  enlaces simbólicos), están dentro de la carpeta de datos. La ficha se
  enseña siempre como texto, nunca como HTML.
- Solo se aceptan peticiones con Host local o de la tailnet (`*.ts.net`).

## Desarrollo

Los PDFs de prueba son inventados y están en `tests/fixtures/data/`, entre ellos
uno de 200 páginas con cinco máquinas en español y francés. `esperado.tsv` dice
en qué página está cada referencia y lo usan los tests. Aparte, en
`tests/fixtures/cruzadas/`, uno con referencias cruzadas (hoja del cajetín
distinta de la página, ida y vuelta de una entrada de PLC, tabla de contactos)
para `tests/cruzadas.rs`. No todos están en el repo: **tras clonar, genéralos
antes de `cargo test`** con:

```sh
python3 tests/fixtures/generar.py
```

`ejemplos/` tiene esquemas inventados con aspecto de plano real (A3, cajetín,
símbolos, referencias cruzadas): `python3 ejemplos/generar.py`.

Antes de cerrar cada fase: `cargo fmt`, `cargo clippy`, `cargo test`.

## Licencia

[GNU Affero General Public License](LICENSE), versión 3 o posterior
(`AGPL-3.0-or-later`).

PDF.js, en `web/vendor/pdfjs/`, es de Mozilla y va con su propia licencia,
[Apache 2.0](web/vendor/pdfjs/LICENSE); sus fuentes y módulos llevan la suya al lado.
