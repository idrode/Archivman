# Hoja de ruta

## Fase 0: Esqueleto
- [x] Proyecto cargo, módulos (`extract`, `index`, `search`, `web`)
- [x] Subcomandos `index`, `search`, `serve` (vacíos), `.gitignore`, README
- [x] Comprobar que `pdftotext` está instalado, con un error claro si falta
- [x] PDFs de prueba inventados en `tests/fixtures/`

Hecho cuando: compila y `--help` muestra los tres subcomandos.

## Fase 1: Indexar y buscar en terminal
- [ ] Extraer texto página por página
- [ ] Índice tantivy (máquina, archivo, página, texto)
- [ ] `search "prensa 15"` con fragmentos
- [ ] Informe de páginas sin texto
- [ ] Tests de referencias, acentos y nombres de máquina

Hecho cuando: con tus PDFs reales (los pruebas tú) encuentras una referencia
y la página es correcta.

## Fase 2: Web y lector
- [ ] Página de búsqueda pensada para móvil
- [ ] PDF.js: abrir en la página del resultado, con zoom cómodo
- [ ] Servir PDFs con peticiones por rangos (esquemas pesados)
- [ ] Acceso por `tailscale serve`
- [ ] Servicio para que arranque solo; el portátil no se suspende al cerrar la tapa

Hecho cuando: desde la nave llegas a la hoja correcta en unos segundos.

## Fase 3: Búsqueda más lista
- [ ] `ficha.md` indexada (alias y averías)
- [ ] Sinónimos español/francés en un archivo editable (prensa = presse)
- [ ] Tolerancia a erratas (no en referencias)
- [ ] Filtros por máquina y tipo (eléctrico, hidráulico)

## Fase 4: Según necesidad
- [ ] OCR para escaneados (solo si el informe de la fase 1 lo justifica)
- [ ] Subir PDFs desde el móvil

## Fuera de alcance por ahora
QR, usuarios y contraseñas, modo sin conexión, búsqueda semántica con IA.

