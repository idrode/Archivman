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
- [x] `ficha.md` indexada: alias, `Tipo <archivo>: ...` y cada nota o avería
      como resultado propio (sale primero); página para verla entera
- [x] Sinónimos español/francés/inglés/italiano en `config/sinonimos.txt`
      (prensa = presse = pressa); el lector resalta lo encontrado de verdad
- [x] Tolerancia a erratas (no en referencias), con aviso «Sin X; resultados para Y»
- [x] Filtro por máquina (terminal `-m` y selector en la web)
- [x] Filtro por tipo (eléctrico, hidráulico, neumático, manual): ficha,
      nombre o contenido; `-t` y segundo selector; etiqueta en el resultado
- [x] Título de hoja del cajetín: pesa más y se enseña en el resultado
- [x] Hojas de lista o índice detrás de los esquemas (`config/hojas.txt`)
- [x] `prensa 15` = `prensa15` = `prensa-15`; direcciones Allen-Bradley por prefijo
- [x] Códigos con barras por tramos (`M4/EV/3A` se encuentra con `M4`, `M4/EV`,
      `EV`) y correcciones del OCR (`MS/EV/2` = `M5/EV/2`)

Hecho cuando: con tus PDFs reales, el informe de `index` pone bien el tipo
(o lo corriges en la ficha), y `bomba`, un alias y una palabra mal escrita
llevan a la hoja correcta.

Pendiente de decidir: los PDFs que mezclan hojas eléctricas e hidráulicas se
quedan sin tipo (tipo por PDF, no por hoja).

## Fase 4: Según necesidad
- [x] OCR para escaneados (101 páginas sin texto lo justificaron): tesseract,
      con caché y pasada girada 90°
- [x] Resaltado en el lector para páginas escaneadas (cajas de palabras del OCR)
- [x] Referencias cruzadas (`/4.2`, `//127.05`): cada marca con su referencia
      por posición, hoja del cajetín → página del PDF, la hoja principal de
      una referencia primero, saltos en los resultados y marcas que se tocan
      en el lector con ↩ para volver
- [x] Documentos de funcionamiento (`<máquina>/lectura/` o `lecturas/`): solo por elementos
      (`Y12`, `-KM3`; ni palabras ni números solos), hasta 3 tarjetas
      «Funcionamiento» antes de los esquemas, y página para leerlos sin buscar
- [x] Subcarpetas a cualquier nivel (`prensa15/puller/variadores/`): su nombre
      se busca, página `/carpeta/…` para entrar en ellas y abrir los PDFs
      enteros, búsqueda dentro de una carpeta (web y `-c`) y dentro de un PDF
      (lupa del lector), y los manuales detrás de los esquemas
- [x] Búsqueda por trozos mientras se escribe (`KM3` → `11KM3`, `11Q` →
      `11QM0`, `bom` → `bomba`) cuando lo escrito no sale entero
- [x] Hojas de cálculo (`.xlsx`, `.xls`, `.ods`…): cada fila es un resultado
      con la cabecera de sus columnas, hasta 3 delante de los esquemas, y
      página `/tabla/…` para verlas con la fila marcada y una lupa que busca
      en todas las hojas del archivo
- [ ] Referencias cruzadas entre PDFs de la misma máquina (hidráulico → eléctrico)
- [ ] Subir PDFs desde el móvil

## Fuera de alcance por ahora
QR, usuarios y contraseñas, modo sin conexión, búsqueda semántica con IA.

