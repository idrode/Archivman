// Tarjetas de resultado y enlaces al lector: los usan la búsqueda general
// (app.js) y la de dentro de una carpeta (carpeta.js).
//
// `vuelta`: parámetros para volver a donde se estaba desde el lector o la
// ficha. q (consulta), m (máquina), t (tipo) y c (carpeta en la que se
// buscaba; si está, se vuelve a ella y no a la página de inicio).

import { animar, icono, pintar } from "./iconos.js";
import { abrirTarjeta } from "./movimiento.js";

const AVISO_OCR = "Página escaneada: texto leído con OCR, puede tener errores";
const ES_LECTURA = /^lecturas?$/i;

/** Ruta con cada parte codificada, sin tocar las barras. */
export const codificarRuta = (ruta) => ruta.split("/").map(encodeURIComponent).join("/");

/** Adónde se vuelve, sacado de los parámetros de la página. */
export function urlVuelta(params) {
  const c = params.get("c");
  const p = new URLSearchParams();
  for (const k of c ? ["q"] : ["q", "m", "t"]) if (params.get(k)) p.set(k, params.get(k));
  const base = c ? `/carpeta/${codificarRuta(c)}` : "/";
  return p.size ? `${base}?${p}` : base;
}

/** Solo los parámetros de vuelta de una página. */
export function paramsVuelta(params) {
  const p = new URLSearchParams();
  for (const k of ["q", "m", "t", "c"]) if (params.get(k)) p.set(k, params.get(k));
  return p;
}

/** Lector en una página. r: {maquina, archivo, pagina, equivalentes?} */
export function urlVisor(r, vuelta) {
  const p = new URLSearchParams(vuelta);
  p.set("file", `/pdf/${encodeURIComponent(r.maquina)}/${codificarRuta(r.archivo)}`);
  // Lo encontrado en lugar de lo escrito (sinónimos, erratas), para resaltarlo
  if (r.equivalentes?.length) p.set("e", r.equivalentes.join(" "));
  return `/vendor/pdfjs/web/viewer.html?${p}#page=${r.pagina}&zoom=page-width`;
}

/** Hoja de cálculo, en la fila del resultado. Sin `tabla` (nombre de la
 * hoja), por la primera. r: {maquina, archivo, tabla?, pagina?, equivalentes?} */
export function urlTabla(r, vuelta) {
  const p = new URLSearchParams(vuelta);
  if (r.tabla) p.set("h", r.tabla);
  if (r.equivalentes?.length) p.set("e", r.equivalentes.join(" "));
  const fila = r.pagina ? `#fila-${r.pagina}` : "";
  return `/tabla/${encodeURIComponent(r.maquina)}/${codificarRuta(r.archivo)}?${p}${fila}`;
}

function conConsulta(vuelta, q) {
  const p = new URLSearchParams(vuelta);
  p.set("q", q);
  return p;
}

export function el(etiqueta, texto, clase) {
  const e = document.createElement(etiqueta);
  if (texto !== undefined) e.textContent = texto;
  if (clase) e.className = clase;
  return e;
}

function etiqueta(texto, clase, titulo) {
  const e = el("span", texto, clase);
  if (titulo) e.title = titulo;
  return e;
}

/** Icono en su círculo, nombre y, a la derecha, un dato corto. */
export function cabecera(nombreIcono, nombre, dato) {
  const insignia = el("span", undefined, "insignia");
  insignia.append(icono(nombreIcono));
  const cab = el("div", undefined, "cabecera");
  cab.append(insignia, el("span", nombre, "maquina"), el("span", dato, "pagina"));
  return cab;
}

function tarjeta(r, vuelta) {
  const li = el("li");
  const esTabla = r.tabla != null;
  const clase = r.nota ? "nota" : esTabla ? "tabla" : r.lectura ? "lectura" : "";
  const a = el("a", undefined, `resultado ${clase}`.trim());
  if (r.nota) a.href = `/ficha/${encodeURIComponent(r.maquina)}?${vuelta}#nota-${r.pagina}`;
  else if (esTabla) a.href = urlTabla(r, vuelta);
  else a.href = urlVisor(r, vuelta);

  // prensa15 › puller › variadores, y debajo el archivo. lectura/ no se
  // enseña: la tarjeta ya dice «Funcionamiento»
  const carpetas = r.archivo.split("/");
  const archivo = carpetas.pop();
  const donde = [r.maquina, ...carpetas.filter((c) => !ES_LECTURA.test(c))].join(" › ");

  let pagina = r.nota ? "ficha" : `${esTabla ? "fila" : "pág."} ${r.pagina}`;
  // La hoja del cajetín, que es la que dicen las referencias (//127.05)
  if (r.hoja != null && !r.nota) pagina += ` · hoja ${r.hoja}`;
  const dibujo = { nota: "nota", tabla: "tabla", lectura: "libro" }[clase] ?? "plano";
  const partes = [cabecera(dibujo, donde, pagina)];

  if (esTabla) {
    const tit = el("div", r.tabla, "titulo");
    tit.append(etiqueta("tabla", "etiqueta"));
    partes.push(tit);
  } else if (r.lectura) {
    // Se abre a pantalla completa antes de ir al lector
    a.addEventListener("click", (e) =>
      abrirTarjeta(a, e, [
        ["Funcionamiento", "rotulo"],
        [archivo, "nombre"],
        [`${donde} · pág. ${r.pagina}`, "detalle"],
      ]),
    );
    const tit = el("div", "Funcionamiento", "titulo");
    if (r.ocr) tit.append(etiqueta("OCR", "ocr", AVISO_OCR));
    partes.push(tit);
  } else if (r.titulo || r.ocr || r.tipo) {
    const tit = el("div", r.titulo || "", "titulo");
    if (r.tipo) tit.append(etiqueta(r.tipo, "etiqueta"));
    if (r.ocr) tit.append(etiqueta("OCR", "ocr", AVISO_OCR));
    if (!r.titulo) tit.classList.add("sin-texto");
    partes.push(tit);
  }

  if (!r.nota) partes.push(el("div", archivo, "archivo"));

  a.append(...partes, fragmento(r));
  li.append(a);
  // Referencias cruzadas de lo buscado: abren la hoja a la que llevan,
  // con la referencia resaltada. Fuera del enlace de la tarjeta (no se
  // puede meter un enlace dentro de otro).
  if (r.saltos?.length) li.append(saltos(r, vuelta));
  return li;
}

function fragmento(r) {
  const frag = el("p", undefined, "fragmento");
  for (const t of r.fragmento) {
    frag.append(t.resaltado ? el("mark", t.texto) : document.createTextNode(t.texto));
  }
  return frag;
}

function saltos(r, vuelta) {
  const div = el("div", undefined, "saltos");
  for (const m of r.saltos) {
    const texto = `${m.referencia} → hoja ${m.hoja}`;
    if (m.destino == null) {
      div.append(etiqueta(`${texto} (no está en este PDF)`, "salto sin-destino"));
      continue;
    }
    const a = el("a", undefined, "salto");
    a.href = urlVisor(
      { ...r, pagina: m.destino, equivalentes: [] },
      conConsulta(vuelta, m.referencia),
    );
    a.append(icono("salto"), texto);
    a.title = `Hoja ${m.hoja}, columna ${m.columna} (pág. ${m.destino})`;
    div.append(a);
  }
  return div;
}

const claveDe = (r) =>
  `${r.nota ? "n" : r.lectura ? "l" : "p"}|${r.maquina}|${r.archivo}|${r.tabla ?? ""}|${r.pagina}`;

/** Pinta resultados en `lista`: al ir escribiendo, solo entran animados los nuevos. */
export class Resultados {
  #lista;
  #vistas = new Set();

  constructor(lista) {
    this.#lista = lista;
  }

  limpiar() {
    this.#vistas = new Set();
    this.#lista.replaceChildren();
  }

  mostrar(resultados, q, vuelta) {
    const ahora = new Set();
    let nuevas = 0;
    const params = conConsulta(vuelta, q);
    const elementos = resultados.map((r) => {
      const li = tarjeta(r, params);
      const clave = claveDe(r);
      ahora.add(clave);
      if (!this.#vistas.has(clave)) {
        li.classList.add("nueva");
        li.style.setProperty("--i", Math.min(nuevas++, 8));
      }
      return li;
    });
    this.#vistas = ahora;
    this.#lista.replaceChildren(...elementos);
    pintar(this.#lista);
    // El libro de las tarjetas de funcionamiento nuevas se abre al entrar
    for (const c of this.#lista.querySelectorAll("li.nueva .lectura .insignia canvas")) {
      animar(c, 800);
    }
  }
}
