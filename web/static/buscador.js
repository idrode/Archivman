// Buscar dentro de un archivo: la lupa del lector de PDF (visor.js) y la de
// las hojas de cálculo (tabla.js). Busca en el índice, con las mismas reglas
// que la búsqueda general (referencias, trozos, acentos, sinónimos, erratas)
// y también en las páginas escaneadas. Da la lista de resultados; al tocar
// uno se cierra y la página va a él.

import { pintarParciales } from "./parciales.js";

const RETARDO_MS = 250;
const MAX_RESULTADOS = 200; // el máximo que da el servidor

/** Icono de la lupa. */
export function lupa() {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  const trazo = document.createElementNS(ns, "path");
  trazo.setAttribute("d", "M16.5 10.5a6 6 0 1 1-12 0a6 6 0 0 1 12 0M15 15l5 5");
  svg.append(trazo);
  return svg;
}

/**
 * Prepara el panel y devuelve la función que lo abre (para el `click` de la
 * lupa). Opciones:
 * - titulo: «Buscar en este PDF»
 * - nada: lo que se dice si no hay resultados
 * - cosas: [singular, plural] de los resultados, en femenino
 * - dentro(): ruta del archivo, con su máquina
 * - rotulo(r): primera línea de cada resultado
 * - elegir(r, {texto, resultados, completo}): al tocar uno, con lo escrito y
 *   todos los de esa búsqueda; `completo` es false si se ha llegado al tope
 */
export function crearBuscador({ titulo, nada, cosas, dentro, rotulo, elegir }) {
  let panel = null; // {caja, entrada, parciales, estado, lista}
  let temporizador = null;
  let peticion = null;
  let origen = null; // el botón que lo abrió

  // Arriba y a pantalla completa: abajo la taparía el teclado del móvil.
  function crearPanel() {
    const caja = document.createElement("div");
    caja.id = "archivmanBuscador";
    caja.hidden = true;
    caja.setAttribute("role", "dialog");
    caja.setAttribute("aria-modal", "true");
    caja.setAttribute("aria-label", titulo);
    // Que PDF.js no tome lo que se escribe por atajos suyos
    caja.addEventListener("keydown", (e) => {
      e.stopPropagation();
      if (e.key === "Escape") cerrar();
    });

    const formulario = document.createElement("form");
    const entrada = document.createElement("input");
    entrada.type = "search";
    entrada.placeholder = titulo;
    entrada.setAttribute("aria-label", titulo);
    entrada.enterKeyHint = "search";
    entrada.autocomplete = "off";
    entrada.autocapitalize = "off";
    entrada.spellcheck = false;
    entrada.addEventListener("input", () => {
      clearTimeout(temporizador);
      temporizador = setTimeout(buscar, RETARDO_MS);
    });
    formulario.addEventListener("submit", (e) => {
      e.preventDefault();
      clearTimeout(temporizador);
      entrada.blur(); // cierra el teclado para ver los resultados
      buscar();
    });
    const cruz = document.createElement("button");
    cruz.type = "button";
    cruz.id = "archivmanCerrar";
    cruz.textContent = "✕";
    cruz.setAttribute("aria-label", "Cerrar");
    cruz.addEventListener("click", cerrar);
    formulario.append(entrada, cruz);

    const parciales = document.createElement("div");
    const estado = document.createElement("p");
    estado.setAttribute("role", "status");
    const lista = document.createElement("ol");
    caja.append(formulario, parciales, estado, lista);
    document.body.append(caja);
    return { caja, entrada, parciales, estado, lista };
  }

  function abrir(e) {
    origen = e?.currentTarget ?? null;
    panel ??= crearPanel();
    panel.caja.hidden = false;
    panel.entrada.focus();
    panel.entrada.select();
  }

  function cerrar() {
    panel.caja.hidden = true;
    origen?.focus();
  }

  // Al tocar una de las referencias que contienen lo escrito.
  function elegirParcial(q) {
    clearTimeout(temporizador);
    panel.entrada.value = q;
    buscar();
  }

  async function buscar() {
    const texto = panel.entrada.value;
    peticion?.abort();
    if (!texto.trim()) {
      panel.parciales.replaceChildren();
      panel.lista.replaceChildren();
      panel.estado.textContent = "";
      return;
    }
    peticion = new AbortController();
    const p = new URLSearchParams({ q: texto, dentro: dentro(), limite: MAX_RESULTADOS });
    try {
      const resp = await fetch(`/api/buscar?${p}`, { signal: peticion.signal });
      const datos = await resp.json();
      const { resultados } = datos;
      pintarParciales(panel.parciales, datos.parciales, texto, elegirParcial);
      const n = resultados.length;
      const completo = n < MAX_RESULTADOS;
      const cuantas =
        n === 0
          ? nada
          : completo
            ? `${n} ${cosas[n === 1 ? 0 : 1]}`
            : `Las ${n} mejores ${cosas[1]}`;
      panel.estado.textContent = datos.error || [datos.aviso, cuantas].filter(Boolean).join(" ");
      const busqueda = { texto, resultados, completo };
      panel.lista.replaceChildren(...resultados.map((r) => fila(r, busqueda)));
      panel.caja.scrollTop = 0;
    } catch (e) {
      if (e.name !== "AbortError") panel.estado.textContent = `Error: ${e.message}`;
    }
  }

  function fila(r, busqueda) {
    const b = document.createElement("button");
    b.type = "button";
    const cab = document.createElement("strong");
    cab.textContent = rotulo(r);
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
      cerrar();
      elegir(r, busqueda);
    });
    const li = document.createElement("li");
    li.append(b);
    return li;
  }

  return abrir;
}
