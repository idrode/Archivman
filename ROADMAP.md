# Hoja de ruta

## Fase 0: Esqueleto
- [x] Proyecto cargo, módulos (`extract`, `index`, `search`, `web`)
- [x] Subcomandos `index`, `search`, `serve` (vacíos), `.gitignore`, README
- [x] Comprobar que `pdftotext` está instalado, con un error claro si falta
- [x] PDFs de prueba inventados en `tests/fixtures/`

Hecho cuando: compila y `--help` muestra los tres subcomandos.

## Fase 1: Indexar y buscar en terminal
- [x] Extraer texto página por página
- [x] Índice tantivy (máquina, archivo, página, texto)
- [x] `search "prensa 15"` con fragmentos
- [x] Informe de páginas sin texto
- [x] Tests de referencias, acentos y nombres de máquina

Hecho cuando: con tus PDFs reales (los pruebas tú) encuentras una referencia
y la página es correcta.

## Fase 2: Web y lector
- [x] Página de búsqueda pensada para móvil
- [x] PDF.js: abrir en la página del resultado, con zoom cómodo
- [x] Servir PDFs con peticiones por rangos (esquemas pesados)
- [ ] Acceso por `tailscale serve` (comando en README; lo ejecutas tú)
- [x] Servicio de usuario que arranca solo
- [ ] Linger y tapa sin suspender (comandos root en README; los ejecutas tú)

Hecho cuando: desde la nave llegas a la hoja correcta en unos segundos.

## Fase 3: Búsqueda más lista
- [ ] `ficha.md` indexada (alias y averías)
- [ ] Sinónimos español/francés en un archivo editable (prensa = presse)
- [ ] Tolerancia a erratas (no en referencias)
- [x] Filtro por máquina (terminal `-m` y selector en la web)
- [ ] Filtro por tipo (eléctrico, hidráulico)
- [x] Título de hoja del cajetín: pesa más y se enseña en el resultado
- [x] Hojas de lista o índice detrás de los esquemas (`config/hojas.txt`)
- [x] `prensa 15` = `prensa15` = `prensa-15`; direcciones Allen-Bradley por prefijo
- [x] Códigos con barras por tramos (`M4/EV/3A` se encuentra con `M4`, `M4/EV`,
      `EV`) y correcciones del OCR (`MS/EV/2` = `M5/EV/2`)

Plan propuesto para lo que queda (pendiente de confirmar; siguiente sesión),
en este orden:
1. Filtro por tipo (eléctrico, hidráulico, neumático, manual). Tipo de cada
   PDF: el de la ficha; si no, por el nombre del archivo; si no, por las
   palabras del contenido. El informe de `index` dice qué tipo puso y por
   qué. Web: segundo desplegable; terminal: `-t`. Etiqueta en el resultado.
2. `ficha.md`: `Alias: ...` (también en el desplegable de máquinas),
   `Tipo <archivo>: hidráulico`, y cada punto de la lista de averías o notas
   como un resultado propio, que sale primero si coincide. Página sencilla
   para ver la ficha entera, solo dentro de la carpeta de datos.
3. Sinónimos en `config/sinonimos.txt` (un grupo por línea; la copia de
   `~/.config/archivman/` manda), nunca en referencias. El lector resalta lo
   que se encontró de verdad (`bomba` marca `pump`).
4. Erratas: solo palabras sin cifras ni símbolos que no aparecen en ningún
   plano; 1 letra (5-7 letras), 2 letras (8 o más). Aviso «Sin X; resultados
   para Y».

## Fase 4: Según necesidad
- [x] OCR para escaneados (101 páginas sin texto lo justificaron): tesseract,
      con caché y pasada girada 90°
- [x] Resaltado en el lector para páginas escaneadas (cajas de palabras del OCR)
- [ ] Subir PDFs desde el móvil

## Fuera de alcance por ahora
QR, usuarios y contraseñas, modo sin conexión, búsqueda semántica con IA.

