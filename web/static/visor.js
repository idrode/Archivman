// Se añade al visor de PDF.js: barra propia abajo (volver a la búsqueda,
// coincidencia anterior/siguiente) y resaltado de lo buscado.
// La página la pone el propio visor con #page=N&zoom=page-width.
//
// La barra es nuestra y va fija abajo, al alcance del pulgar: la de PDF.js
// no cabe en un móvil y no hay que depender de ella para moverse.

const app = window.PDFViewerApplication;

// Sin panel lateral al abrir, aunque el PDF lo pida (/PageMode /UseOutlines o
// /UseThumbs, típico de manuales). Debe fijarse antes de que arranque el visor
// (este módulo corre antes de DOMContentLoaded). No vale #pagemode=none: en
// PDF.js 6.5 el panel ya abierto se cierra a medias y queda tapando la página.
const SIN_PANEL = 0; // SidebarView.NONE
window.PDFViewerApplicationOptions?.set("sidebarViewOnLoad", SIN_PANEL);

const params = new URLSearchParams(location.search);
const q = params.get("q") || "";
// Palabras de la página encontradas en lugar de las escritas (sinónimos o
// erratas corregidas): se resaltan también (bomba marca pump).
const equivalentes = params.get("e") || "";
const maquina = params.get("m") || "";
const tipo = params.get("t") || "";
// Página del resultado; se lee antes de que el visor cambie el hash.
const objetivo = Number(new URLSearchParams(location.hash.slice(1)).get("page")) || 1;

// Mismas reglas que la búsqueda: el guion inicial no cuenta (-KM3 = KM3).
function terminos(texto) {
  return (texto.match(/\S+/g) || [])
    .map((t) => t.replace(/^-(?=[\p{L}\p{N}])/u, ""))
    .map((t) => t.replace(/[.,;:]+$/, ""))
    .filter((t) => /[\p{L}\p{N}]/u.test(t));
}

const lista = [...new Set(terminos(`${q} ${equivalentes}`))];

// --- Centrar y ampliar en lo encontrado -----------------------------------
// Los esquemas suelen ser A3 apaisados: en el móvil, ajustados al ancho, se
// ven 2 o 3 hojas a la vez. Si lo encontrado queda arriba (como lo deja
// PDF.js), en el centro de la pantalla está la hoja siguiente y al ampliar
// se acaba en ella. Por eso lo encontrado va al centro y el zoom de los
// botones + y − amplía desde ahí, no desde la esquina de arriba.

const contenedor = () => document.getElementById("viewerContainer");

function centrarEn(el) {
  const c = contenedor();
  if (!c || !el) return;
  const rc = c.getBoundingClientRect();
  const r = el.getBoundingClientRect();
  c.scrollTop += r.top + r.height / 2 - (rc.top + c.clientHeight / 2);
  c.scrollLeft += r.left + r.width / 2 - (rc.left + c.clientWidth / 2);
}

// Hoja del resultado: centrada si cabe entera en la pantalla (apaisadas);
// si es más alta (A4 ajustado al ancho), desde arriba.
function centrarPagina(n) {
  const div = app.pdfViewer?.getPageView(n - 1)?.div;
  if (div && div.offsetHeight <= contenedor().clientHeight) centrarEn(div);
  else app.page = n;
}

// Coincidencia elegida (texto o marca del OCR) si su centro está en pantalla.
function encontradoVisible() {
  const c = contenedor();
  const el = document.querySelector(".highlight.selected, .archivmanMarca.actual");
  if (!c || !el) return null;
  const rc = c.getBoundingClientRect();
  const r = el.getBoundingClientRect();
  const x = r.left + r.width / 2;
  const y = r.top + r.height / 2;
  return x >= rc.left && x <= rc.right && y >= rc.top && y <= rc.bottom ? el : null;
}

// Hoja (div de PDF.js) en el centro de la pantalla.
function hojaDelCentro() {
  const c = contenedor();
  if (!c) return null;
  const r = c.getBoundingClientRect();
  return document
    .elementsFromPoint(r.left + r.width / 2, r.top + r.height / 2)
    .find((e) => e.classList?.contains("page"));
}

// Punto que se queda quieto al ampliar: lo encontrado si se ve; si no, el
// centro de la pantalla.
function origenZoom() {
  const c = contenedor();
  if (!c) return undefined;
  const el = encontradoVisible();
  const r = (el || c).getBoundingClientRect();
  return [r.left + r.width / 2, r.top + r.height / 2];
}

// Punto de la hoja (en fracciones de su ancho y alto) que hay en (x, y).
function anclaEn([x, y]) {
  const div = document.elementsFromPoint(x, y).find((e) => e.classList?.contains("page"));
  if (!div) return null;
  const r = div.getBoundingClientRect();
  return { div, fx: (x - r.left) / r.width, fy: (y - r.top) / r.height };
}

// Desplaza la vista para que ese punto de la hoja quede en (x, y).
function fijarAncla({ div, fx, fy }, [x, y]) {
  const r = div.getBoundingClientRect();
  const dx = r.left + fx * r.width - x;
  const dy = r.top + fy * r.height - y;
  if (Math.abs(dx) >= 0.5 || Math.abs(dy) >= 0.5) app.pdfViewer.panBy(-dx, -dy);
}

if (app) {
  // Todo zoom pasa por aquí: pellizco (muchos pasos pequeños), rueda,
  // botones + y − y teclado.
  // - Botones y teclado: PDF.js no les da punto fijo (amplía desde la
  //   esquina de arriba); se usa lo encontrado o el centro.
  // - En cada paso, el punto de la hoja que había bajo los dedos se vuelve
  //   a poner bajo los dedos (más lo que se hayan movido). PDF.js lo calcula
  //   desde la esquina de la primera hoja visible y en el móvil, paso a
  //   paso, se desvía hasta acabar en otra hoja.
  // - Durante un mismo pellizco el ancla es la del primer paso: si se
  //   recalculara en cada uno, las fracciones de píxel que se pierden al
  //   desplazar se irían sumando.
  let anclaPellizco = null;
  const updateZoom = app.updateZoom;
  app.updateZoom = function (steps, scaleFactor, origin, pan) {
    const o = origin ?? origenZoom();
    const pellizco = Array.isArray(pan);
    let ancla = pellizco ? anclaPellizco : null;
    if (!ancla && o) ancla = anclaEn(o);
    if (pellizco) anclaPellizco = ancla;
    const r = updateZoom.call(this, steps, scaleFactor, o, pan);
    if (ancla) fijarAncla(ancla, [o[0] + (pan?.[0] ?? 0), o[1] + (pan?.[1] ?? 0)]);
    return r;
  };
  const finPellizco = app.touchPinchEndCallback;
  app.touchPinchEndCallback = function (...args) {
    anclaPellizco = null;
    return finPellizco.apply(this, args);
  };
}

// Zoom por nombre ("ajustar al ancho", "página entera") y girar el móvil
// con uno de esos puestos: PDF.js lo hace desde arriba. Si lo encontrado
// estaba a la vista, se vuelve a centrar.
function centrarAlCambiarZoom() {
  let proto = Object.getPrototypeOf(app.pdfViewer);
  let desc;
  while (proto && !(desc = Object.getOwnPropertyDescriptor(proto, "currentScaleValue"))) {
    proto = Object.getPrototypeOf(proto);
  }
  if (!desc?.set) return;
  Object.defineProperty(app.pdfViewer, "currentScaleValue", {
    configurable: true,
    get() {
      return desc.get.call(this);
    },
    set(valor) {
      const el = encontradoVisible();
      const hoja = hojaDelCentro();
      desc.set.call(this, valor);
      if (el) centrarEn(el);
      else if (hoja && hoja.offsetHeight <= contenedor().clientHeight) centrarEn(hoja);
    },
  });
}

// La coincidencia elegida (al abrir y con ◀ / ▶) va al centro, no arriba.
// Mismas condiciones que PDFFindController.scrollMatchIntoView.
function centrarCoincidencias() {
  const fc = app.findController;
  if (!fc) return;
  fc.scrollMatchIntoView = function ({ element = null, pageIndex = -1, matchIndex = -1 }) {
    if (!this._scrollMatches || !element) return;
    if (matchIndex === -1 || matchIndex !== this._selected.matchIdx) return;
    if (pageIndex === -1 || pageIndex !== this._selected.pageIdx) return;
    this._scrollMatches = false;
    centrarEn(element);
  };
}

// Máquina y archivo del PDF abierto, sacados de file=/pdf/<maquina>/<archivo>
function pdfAbierto() {
  const m = (params.get("file") || "").match(/^\/pdf\/([^/]+)\/(.+)$/);
  if (!m) return null;
  return {
    maquina: decodeURIComponent(m[1]),
    archivo: m[2].split("/").map(decodeURIComponent).join("/"),
  };
}

// --- Marcas en páginas escaneadas (texto leído con OCR) -------------------
// El PDF no tiene texto en esas páginas, así que PDF.js no puede resaltar:
// el servidor dice dónde está cada palabra y aquí se pinta un recuadro.

let marcasOcr = []; // [{pagina, marcas: [{x, y, w, h}]}], cajas en fracciones
let listaOcr = []; // todas en orden: [{pagina, i}]
let actualOcr = -1;
let totalPdfjs = 0; // coincidencias que encuentra PDF.js en el texto
let pendiente = null; // marca a la que ir cuando se pinte su página
let marcasCargadas = Promise.resolve();

async function cargarMarcas() {
  const pdf = pdfAbierto();
  if (!pdf || !lista.length) return;
  try {
    const buscado = `${q} ${equivalentes}`.trim();
    const resp = await fetch(`/api/marcas?${new URLSearchParams({ ...pdf, q: buscado })}`);
    if (!resp.ok) return;
    marcasOcr = await resp.json();
  } catch {
    return;
  }
  listaOcr = marcasOcr.flatMap((p) => p.marcas.map((_, i) => ({ pagina: p.pagina, i })));
  if (!listaOcr.length) return;
  // Se empieza en la primera marca de la página del resultado (o la siguiente)
  actualOcr = Math.max(0, listaOcr.findIndex((m) => m.pagina >= objetivo));
  // Si la página del resultado tiene marcas, se centra la primera al pintarla
  if (listaOcr[actualOcr].pagina === objetivo) pendiente = listaOcr[actualOcr];
  // Las páginas que ya estén pintadas no volverán a avisar
  const visor = app.pdfViewer;
  for (let i = 0; i < (visor?.pagesCount || 0); i++) {
    const vista = visor.getPageView(i);
    if (vista?.div.querySelector("canvas")) pintarMarcas(vista.id, vista.div);
  }
  actualizarNavegacion();
}

function pintarMarcas(numero, div) {
  const pagina = marcasOcr.find((p) => p.pagina === numero);
  if (!pagina) return;
  div.querySelector(".archivmanMarcas")?.remove();
  const capa = document.createElement("div");
  capa.className = "archivmanMarcas";
  pagina.marcas.forEach((m, i) => {
    const caja = document.createElement("div");
    caja.className = "archivmanMarca";
    caja.dataset.indice = String(i);
    // Un poco de margen alrededor de la palabra
    caja.style.left = `${(m.x - 0.003) * 100}%`;
    caja.style.top = `${(m.y - 0.003) * 100}%`;
    caja.style.width = `${(m.w + 0.006) * 100}%`;
    caja.style.height = `${(m.h + 0.006) * 100}%`;
    capa.append(caja);
  });
  div.append(capa);
  marcarActual();
  if (pendiente && pendiente.pagina === numero) {
    const destino = pendiente;
    pendiente = null;
    llevarA(destino);
  }
}

function marcarActual() {
  for (const el of document.querySelectorAll(".archivmanMarca.actual")) {
    el.classList.remove("actual");
  }
  const m = listaOcr[actualOcr];
  if (!m || totalPdfjs) return;
  const el = document.querySelector(
    `.page[data-page-number="${m.pagina}"] .archivmanMarca[data-indice="${m.i}"]`,
  );
  el?.classList.add("actual");
  return el;
}

function llevarA(m) {
  const el = marcarActual();
  if (el) {
    el.scrollIntoView({ block: "center", inline: "center", behavior: "smooth" });
  } else {
    pendiente = m; // aún sin pintar: se hace al renderizarse la página
    app.page = m.pagina;
  }
}

function moverOcr(paso) {
  if (!listaOcr.length) return;
  actualOcr = (actualOcr + paso + listaOcr.length) % listaOcr.length;
  const m = listaOcr[actualOcr];
  if (app.page !== m.pagina) {
    pendiente = m;
    app.page = m.pagina;
    // Si la página ya estaba pintada no habrá evento: se intenta ya
    requestAnimationFrame(() => {
      if (pendiente === m && marcarActual()) {
        pendiente = null;
        llevarA(m);
      }
    });
  } else {
    llevarA(m);
  }
  actualizarNavegacion();
}

// Si PDF.js encuentra lo buscado en el texto, se navega con su búsqueda; si
// no (PDF escaneado), con las marcas del OCR.
function actualizarNavegacion(matchesCount) {
  if (matchesCount) totalPdfjs = matchesCount.total;
  if (totalPdfjs) {
    if (matchesCount) pintarContador(matchesCount);
  } else if (listaOcr.length) {
    pintarContador({ current: actualOcr + 1, total: listaOcr.length });
    marcarActual();
  } else if (matchesCount) {
    pintarContador(matchesCount);
  }
}

function moverse(haciaAtras) {
  if (totalPdfjs || !listaOcr.length) buscar("again", haciaAtras);
  else moverOcr(haciaAtras ? -1 : 1);
}

function urlBuscador() {
  const p = new URLSearchParams();
  if (q) p.set("q", q);
  if (maquina) p.set("m", maquina);
  if (tipo) p.set("t", tipo);
  const s = p.toString();
  return s ? `/?${s}` : "/";
}

function boton(id, texto, etiqueta, alPulsar) {
  const b = document.createElement("button");
  b.type = "button";
  b.id = id;
  b.textContent = texto;
  b.setAttribute("aria-label", etiqueta);
  b.addEventListener("click", alPulsar);
  return b;
}

let contador;
let anterior;
let siguiente;

function buscar(tipo, haciaAtras) {
  app.eventBus.dispatch("find", {
    source: window,
    type: tipo,
    query: lista,
    caseSensitive: false,
    entireWord: true, // X1:15 no marca X1:150
    highlightAll: true,
    findPrevious: haciaAtras,
    matchDiacritics: false, // electrovalvula = electroválvula
  });
}

function pintarContador({ current, total }) {
  if (!contador) return;
  contador.textContent = total ? `${current} / ${total}` : "0 / 0";
  anterior.disabled = siguiente.disabled = total < 2;
}

function barra() {
  const nav = document.createElement("nav");
  nav.id = "archivmanBarra";
  nav.setAttribute("aria-label", "archivman");

  // Enlace, no history.back(): vuelve siempre a los resultados, aunque se
  // haya entrado desde otro sitio.
  const volver = document.createElement("a");
  volver.id = "archivmanVolver";
  volver.href = urlBuscador();
  volver.textContent = "← Buscar";
  nav.append(volver);

  if (lista.length) {
    anterior = boton("archivmanAnterior", "◀", "Coincidencia anterior", () => moverse(true));
    siguiente = boton("archivmanSiguiente", "▶", "Coincidencia siguiente", () =>
      moverse(false),
    );
    contador = document.createElement("span");
    contador.id = "archivmanContador";
    contador.textContent = "…";
    contador.setAttribute("aria-live", "polite");
    anterior.disabled = siguiente.disabled = true;
    nav.append(anterior, contador, siguiente);
  }
  document.body.append(nav);
  document.body.classList.add("archivmanConBarra");
}

async function resaltar() {
  if (!lista.length || !app) return;
  await app.initializedPromise;
  centrarCoincidencias();
  centrarAlCambiarZoom();
  app.eventBus.on("updatefindmatchescount", (e) => actualizarNavegacion(e.matchesCount));
  app.eventBus.on("updatefindcontrolstate", (e) => {
    if (e.matchesCount) actualizarNavegacion(e.matchesCount);
  });
  // Marcas del OCR: se piden al tener las páginas y se pintan (y repintan al
  // hacer zoom) cada vez que PDF.js dibuja una página.
  app.eventBus.on(
    "pagesinit",
    () => {
      marcasCargadas = cargarMarcas();
    },
    { once: true },
  );
  app.eventBus.on("pagerendered", (e) => pintarMarcas(e.pageNumber, e.source.div));
  app.eventBus.on("pagesloaded", () => buscar("", false), { once: true });
  app.eventBus.on("updatefindcontrolstate", () => setTimeout(colocarInicio, 300), {
    once: true,
  });
}

// Tras la primera búsqueda de PDF.js: si eligió una coincidencia de la hoja
// del resultado, ya la centra él (centrarCoincidencias). Si la eligió en otra
// hoja (p. ej. se encontró por el nombre de la carpeta) o no hay ninguna, se
// vuelve a la hoja del resultado, centrada; el resaltado se queda.
async function colocarInicio() {
  await marcasCargadas;
  const fc = app.findController;
  if (fc._selected.pageIdx + 1 === objetivo) return;
  // Que no salte después a esa otra hoja cuando se pinte (p. ej. al ampliar)
  fc._scrollMatches = false;
  // En hojas escaneadas centra la marca del OCR
  if (listaOcr.some((m) => m.pagina === objetivo)) return;
  centrarPagina(objetivo);
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", barra, { once: true });
} else {
  barra();
}
resaltar();
