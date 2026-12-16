// Se añade al visor de PDF.js: barra propia abajo (volver a la búsqueda,
// volver de un salto, coincidencia anterior/siguiente), resaltado de lo
// buscado y referencias cruzadas que se pueden tocar.
// La página la pone el propio visor con #page=N&zoom=page-width.
//
// La barra es nuestra y va fija abajo, al alcance del pulgar: la de PDF.js
// no cabe en un móvil y no hay que depender de ella para moverse.

import { pintarParciales } from "./parciales.js";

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
// Carpeta desde la que se abrió (prensa15/puller), si no fue desde la búsqueda.
const carpeta = params.get("c") || "";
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

// Lo que se resalta ahora: lo buscado o, tras tocar una referencia cruzada,
// esa referencia (en la hoja de destino se marca I:5.2). Y la página que se
// quiere ver: la del resultado o la del último salto.
let consulta = lista;
let textoConsulta = `${q} ${equivalentes}`.trim();
let objetivoActual = objetivo;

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
    // Al volver de un salto la vista se queda como estaba
    if (quieto) this._scrollMatches = false;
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

// Repinta una capa en las páginas que ya están dibujadas (no volverán a
// avisar con pagerendered).
function repintar(pintar) {
  const visor = app.pdfViewer;
  for (let i = 0; i < (visor?.pagesCount || 0); i++) {
    const vista = visor.getPageView(i);
    if (vista?.div.querySelector("canvas")) pintar(vista.id, vista.div);
  }
}

async function cargarMarcas() {
  // Lo de la consulta anterior (antes de un salto) fuera
  marcasOcr = [];
  listaOcr = [];
  actualOcr = -1;
  pendiente = null;
  const pdf = pdfAbierto();
  if (pdf && consulta.length) {
    try {
      const resp = await fetch(`/api/marcas?${new URLSearchParams({ ...pdf, q: textoConsulta })}`);
      if (resp.ok) marcasOcr = await resp.json();
    } catch {
      // Sin marcas del OCR
    }
  }
  listaOcr = marcasOcr.flatMap((p) => p.marcas.map((_, i) => ({ pagina: p.pagina, i })));
  repintar(pintarMarcas);
  if (!listaOcr.length) return;
  // Se empieza en la primera marca de la página del resultado (o la siguiente)
  actualOcr = Math.max(0, listaOcr.findIndex((m) => m.pagina >= objetivoActual));
  // Si la página del resultado tiene marcas, se centra la primera al pintarla
  // (al volver de un salto no: la vista se queda como estaba)
  if (!quieto && listaOcr[actualOcr].pagina === objetivoActual) {
    pendiente = listaOcr[actualOcr];
    const vista = app.pdfViewer?.getPageView(objetivoActual - 1);
    if (vista?.div.querySelector("canvas")) pintarMarcas(vista.id, vista.div);
  }
  actualizarNavegacion();
}

function pintarMarcas(numero, div) {
  div.querySelector(".archivmanMarcas")?.remove();
  const pagina = marcasOcr.find((p) => p.pagina === numero);
  if (!pagina) return;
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
  quieto = false;
  if (totalPdfjs || !listaOcr.length) buscar("again", haciaAtras);
  else moverOcr(haciaAtras ? -1 : 1);
}

function urlBuscador() {
  const p = new URLSearchParams();
  if (q) p.set("q", q);
  if (carpeta) {
    const ruta = carpeta.split("/").map(encodeURIComponent).join("/");
    return `/carpeta/${ruta}${p.size ? `?${p}` : ""}`;
  }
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
let vuelta;
let aviso;

function buscar(tipo, haciaAtras) {
  app.eventBus.dispatch("find", {
    source: window,
    type: tipo,
    query: consulta,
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
  const destino = carpeta ? "Carpeta" : "Buscar";
  volver.setAttribute("aria-label", `Volver: ${destino}`);
  // En pantallas estrechas solo cabe la flecha (visor.css)
  const texto = document.createElement("span");
  texto.className = "texto";
  texto.textContent = ` ${destino}`;
  volver.append("←", texto);
  nav.append(volver);

  // Buscar dentro de este PDF
  if (pdfAbierto()) {
    nav.append(boton("archivmanLupa", "", "Buscar en este PDF", abrirBuscador));
    nav.lastChild.append(lupa());
  }

  // Vuelta de los saltos por referencias cruzadas (solo tras saltar)
  vuelta = boton("archivmanVuelta", "↩", "Volver a donde estaba antes del salto", volverDelSalto);
  vuelta.hidden = true;

  // Coincidencias: siempre se crean, porque tras un salto se busca la
  // referencia aunque se haya abierto el PDF sin buscar nada.
  anterior = boton("archivmanAnterior", "◀", "Coincidencia anterior", () => moverse(true));
  siguiente = boton("archivmanSiguiente", "▶", "Coincidencia siguiente", () => moverse(false));
  contador = document.createElement("span");
  contador.id = "archivmanContador";
  contador.textContent = "…";
  contador.setAttribute("aria-live", "polite");
  anterior.disabled = siguiente.disabled = true;
  nav.append(vuelta, anterior, contador, siguiente);

  aviso = document.createElement("div");
  aviso.id = "archivmanAviso";
  aviso.setAttribute("role", "status");
  aviso.hidden = true;

  document.body.append(nav, aviso);
  document.body.classList.add("archivmanConBarra");
  mostrarNavegacion();
}

// ◀ / ▶ y el contador, solo si hay algo que resaltar.
function mostrarNavegacion() {
  if (!contador) return;
  anterior.hidden = siguiente.hidden = contador.hidden = !consulta.length;
}

let temporizadorAviso = null;

function avisar(texto) {
  if (!aviso) return;
  aviso.textContent = texto;
  aviso.hidden = false;
  clearTimeout(temporizadorAviso);
  temporizadorAviso = setTimeout(() => {
    aviso.hidden = true;
  }, 3500);
}

// --- Buscar dentro de este PDF --------------------------------------------
// Busca en el índice, no con la búsqueda de PDF.js: mismas reglas que la
// general (referencias, trozos, acentos, sinónimos, erratas) y también en las
// páginas escaneadas. Da la lista de páginas; al tocar una se va a ella con
// lo buscado resaltado, y ↩ vuelve a donde se estaba.

const RETARDO_MS = 250;
const MAX_PAGINAS = 200; // el máximo que da el servidor
let panel = null; // {caja, entrada, parciales, estado, lista}
let temporizadorBusqueda = null;
let peticion = null;

function lupa() {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  const trazo = document.createElementNS(ns, "path");
  trazo.setAttribute("d", "M16.5 10.5a6 6 0 1 1-12 0a6 6 0 0 1 12 0M15 15l5 5");
  svg.append(trazo);
  return svg;
}

// Arriba y a pantalla completa: abajo la taparía el teclado del móvil.
function crearPanel() {
  const caja = document.createElement("div");
  caja.id = "archivmanBuscador";
  caja.hidden = true;
  caja.setAttribute("role", "dialog");
  caja.setAttribute("aria-modal", "true");
  caja.setAttribute("aria-label", "Buscar en este PDF");
  // Que PDF.js no tome lo que se escribe por atajos suyos
  caja.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Escape") cerrarBuscador();
  });

  const formulario = document.createElement("form");
  const entrada = document.createElement("input");
  entrada.type = "search";
  entrada.placeholder = "Buscar en este PDF";
  entrada.setAttribute("aria-label", "Buscar en este PDF");
  entrada.enterKeyHint = "search";
  entrada.autocomplete = "off";
  entrada.autocapitalize = "off";
  entrada.spellcheck = false;
  entrada.addEventListener("input", () => {
    clearTimeout(temporizadorBusqueda);
    temporizadorBusqueda = setTimeout(buscarEnPdf, RETARDO_MS);
  });
  formulario.addEventListener("submit", (e) => {
    e.preventDefault();
    clearTimeout(temporizadorBusqueda);
    entrada.blur(); // cierra el teclado para ver los resultados
    buscarEnPdf();
  });
  formulario.append(entrada, boton("archivmanCerrar", "✕", "Cerrar", cerrarBuscador));

  const parciales = document.createElement("div");
  const estado = document.createElement("p");
  estado.setAttribute("role", "status");
  const lista = document.createElement("ol");
  caja.append(formulario, parciales, estado, lista);
  document.body.append(caja);
  return { caja, entrada, parciales, estado, lista };
}

// Al tocar una de las referencias que contienen lo escrito.
function elegirParcial(q) {
  clearTimeout(temporizadorBusqueda);
  panel.entrada.value = q;
  buscarEnPdf();
}

function abrirBuscador() {
  panel ??= crearPanel();
  panel.caja.hidden = false;
  panel.entrada.focus();
  panel.entrada.select();
}

function cerrarBuscador() {
  panel.caja.hidden = true;
  document.getElementById("archivmanLupa")?.focus();
}

async function buscarEnPdf() {
  const texto = panel.entrada.value;
  peticion?.abort();
  if (!texto.trim()) {
    panel.parciales.replaceChildren();
    panel.lista.replaceChildren();
    panel.estado.textContent = "";
    return;
  }
  peticion = new AbortController();
  const pdf = pdfAbierto();
  const p = new URLSearchParams({
    q: texto,
    dentro: `${pdf.maquina}/${pdf.archivo}`,
    limite: MAX_PAGINAS,
  });
  try {
    const resp = await fetch(`/api/buscar?${p}`, { signal: peticion.signal });
    const datos = await resp.json();
    pintarParciales(panel.parciales, datos.parciales, texto, elegirParcial);
    const n = datos.resultados.length;
    const cuantas =
      n === 0
        ? "No sale en este PDF."
        : n === 1
          ? "1 página"
          : n === MAX_PAGINAS
            ? `Las ${n} mejores páginas`
            : `${n} páginas`;
    panel.estado.textContent = datos.error || [datos.aviso, cuantas].filter(Boolean).join(" ");
    panel.lista.replaceChildren(...datos.resultados.map((r) => filaPagina(r, texto)));
    panel.caja.scrollTop = 0;
  } catch (e) {
    if (e.name !== "AbortError") panel.estado.textContent = `Error: ${e.message}`;
  }
}

function filaPagina(r, texto) {
  const b = document.createElement("button");
  b.type = "button";
  const cab = document.createElement("strong");
  cab.textContent = [`pág. ${r.pagina}`, r.hoja != null && `hoja ${r.hoja}`, r.titulo, r.ocr && "OCR"]
    .filter(Boolean)
    .join(" · ");
  const frag = document.createElement("span");
  for (const t of r.fragmento) {
    if (t.resaltado) {
      const m = document.createElement("mark");
      m.textContent = t.texto;
      frag.append(m);
    } else {
      frag.append(t.texto);
    }
  }
  b.append(cab, frag);
  b.addEventListener("click", () => {
    cerrarBuscador();
    apilar();
    // Con los sinónimos y las erratas corregidas de esa página
    const todo = [texto, ...(r.equivalentes || [])].join(" ");
    ir(r.pagina, [...new Set(terminos(todo))], todo);
  });
  const li = document.createElement("li");
  li.append(b);
  return li;
}

// --- Referencias cruzadas (//127.05 = hoja 127, columna 5) ----------------
// Cada marca de la hoja se puede tocar: lleva a la página del PDF de esa
// hoja y resalta allí la referencia de la que habla (I:5.2). ↩ vuelve a
// donde se estaba, paso a paso (tarjeta → sensor → otra hoja → ↩ ↩).

let cruzadas = []; // [{pagina, hoja, marcas: [{referencia, hoja, columna, destino, x, y, w, h}]}]
const pila = []; // de dónde se saltó: [{pagina, top, left, escala, consulta, texto}]
// Tras volver, la búsqueda no debe mover la vista (se deja como estaba).
let quieto = false;

async function cargarCruzadas() {
  const pdf = pdfAbierto();
  if (!pdf) return;
  try {
    const resp = await fetch(`/api/cruzadas?${new URLSearchParams(pdf)}`);
    if (!resp.ok) return;
    cruzadas = await resp.json();
  } catch {
    return;
  }
  repintar(pintarCruzadas);
}

function pintarCruzadas(numero, div) {
  div.querySelector(".archivmanSaltos")?.remove();
  const pagina = cruzadas.find((p) => p.pagina === numero);
  if (!pagina?.marcas.length) return;
  const capa = document.createElement("div");
  capa.className = "archivmanSaltos";
  for (const m of pagina.marcas) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = m.destino ? "archivmanSalto" : "archivmanSalto sinDestino";
    b.style.left = `${m.x * 100}%`;
    b.style.top = `${m.y * 100}%`;
    b.style.width = `${m.w * 100}%`;
    b.style.height = `${m.h * 100}%`;
    const ref = m.referencia ? `${m.referencia}: ` : "";
    b.setAttribute("aria-label", `${ref}ir a la hoja ${m.hoja}, columna ${m.columna}`);
    b.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      saltar(m);
    });
    capa.append(b);
  }
  div.append(capa);
}

// Guarda dónde se está, para volver con ↩.
function apilar() {
  const c = contenedor();
  pila.push({
    pagina: app.page,
    top: c.scrollTop,
    left: c.scrollLeft,
    escala: app.pdfViewer.currentScaleValue,
    consulta,
    texto: textoConsulta,
  });
}

function saltar(m) {
  if (!m.destino) {
    avisar(`La hoja ${m.hoja} no está en este PDF`);
    return;
  }
  apilar();
  const ref = m.referencia ? ` · ${m.referencia}` : "";
  avisar(`Hoja ${m.hoja}, columna ${m.columna}${ref}`);
  ir(m.destino, m.referencia ? terminos(m.referencia) : [], m.referencia);
}

function volverDelSalto() {
  const antes = pila.pop();
  if (antes) ir(antes.pagina, antes.consulta, antes.texto, antes);
}

// Cambia lo resaltado y va a una página. Con `posicion` (al volver) deja la
// vista exactamente como estaba, con su zoom.
function ir(pagina, nueva, texto, posicion) {
  consulta = nueva;
  textoConsulta = texto;
  objetivoActual = pagina;
  totalPdfjs = 0;
  quieto = Boolean(posicion);
  vuelta.hidden = !pila.length;
  vuelta.textContent = pila.length > 1 ? `↩ ${pila.length}` : "↩";
  mostrarNavegacion();
  app.page = pagina; // la búsqueda empieza en la página actual
  if (posicion) {
    if (app.pdfViewer.currentScaleValue !== posicion.escala) {
      app.pdfViewer.currentScaleValue = posicion.escala;
    }
    const c = contenedor();
    c.scrollTop = posicion.top;
    c.scrollLeft = posicion.left;
  } else {
    centrarPagina(pagina);
  }
  if (consulta.length) {
    if (!posicion) {
      app.eventBus.on("updatefindcontrolstate", () => setTimeout(colocarInicio, 300), {
        once: true,
      });
    }
    buscar("", false);
  } else {
    // Marca sin referencia: a la hoja, sin resaltar nada
    app.eventBus.dispatch("findbarclose", { source: window });
    pintarContador({ current: 0, total: 0 });
  }
  marcasCargadas = cargarMarcas();
}

async function iniciar() {
  if (!app) return;
  await app.initializedPromise;
  centrarCoincidencias();
  centrarAlCambiarZoom();
  app.eventBus.on("updatefindmatchescount", (e) => actualizarNavegacion(e.matchesCount));
  app.eventBus.on("updatefindcontrolstate", (e) => {
    if (e.matchesCount) actualizarNavegacion(e.matchesCount);
  });
  // Marcas del OCR y referencias cruzadas: se piden al tener las páginas y
  // se pintan (y repintan al hacer zoom) cada vez que PDF.js dibuja una.
  app.eventBus.on(
    "pagesinit",
    () => {
      cargarCruzadas();
      if (lista.length) marcasCargadas = cargarMarcas();
    },
    { once: true },
  );
  app.eventBus.on("pagerendered", (e) => {
    pintarMarcas(e.pageNumber, e.source.div);
    pintarCruzadas(e.pageNumber, e.source.div);
  });
  if (!lista.length) return;
  app.eventBus.on("pagesloaded", () => buscar("", false), { once: true });
  app.eventBus.on("updatefindcontrolstate", () => setTimeout(colocarInicio, 300), {
    once: true,
  });
}

// Tras buscar (al abrir o tras un salto): si PDF.js eligió una coincidencia
// de la hoja que se quiere ver, ya la centra él (centrarCoincidencias). Si la
// eligió en otra hoja (p. ej. se encontró por el nombre de la carpeta) o no
// hay ninguna, se vuelve a esa hoja, centrada; el resaltado se queda.
async function colocarInicio() {
  await marcasCargadas;
  if (quieto) return;
  const fc = app.findController;
  if (fc._selected.pageIdx + 1 === objetivoActual) return;
  // Que no salte después a esa otra hoja cuando se pinte (p. ej. al ampliar)
  fc._scrollMatches = false;
  // En hojas escaneadas centra la marca del OCR
  if (listaOcr.some((m) => m.pagina === objetivoActual)) return;
  centrarPagina(objetivoActual);
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", barra, { once: true });
} else {
  barra();
}
iniciar();
