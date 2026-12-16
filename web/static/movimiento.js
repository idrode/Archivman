// Movimiento al estilo Material: onda al tocar y la tarjeta de
// funcionamiento que se abre a pantalla completa antes de ir al lector.
// Con «reducir movimiento» en el sistema no se anima nada.

import { animar, icono, reducido } from "./iconos.js";

const TOCABLES = ".resultado, .boton, .salto, #volver";
const APERTURA_MS = 420;

/** Onda desde el dedo en lo que se toca dentro de `raiz`. */
export function ondas(raiz = document) {
  raiz.addEventListener("pointerdown", (e) => {
    const el = e.target.closest?.(TOCABLES);
    if (!el || reducido()) return;
    const r = el.getBoundingClientRect();
    const onda = document.createElement("span");
    onda.className = "onda";
    const lado = Math.hypot(r.width, r.height) * 2;
    onda.style.setProperty("--x", `${e.clientX - r.left - lado / 2}px`);
    onda.style.setProperty("--y", `${e.clientY - r.top - lado / 2}px`);
    onda.style.setProperty("--lado", `${lado}px`);
    el.append(onda);
    onda.addEventListener("animationend", () => onda.remove());
  });
}

/**
 * Abre la tarjeta `a` (un enlace): crece desde donde está hasta llenar la
 * pantalla mientras el libro se abre, y entonces va a su enlace.
 * `textos`: lo que se lee en ella mientras se abre.
 */
export function abrirTarjeta(a, e, textos) {
  if (e.defaultPrevented || e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) {
    return;
  }
  if (reducido()) return; // se va al enlace sin más
  e.preventDefault();
  const r = a.getBoundingClientRect();
  const capa = document.createElement("div");
  capa.className = "apertura";
  capa.setAttribute("aria-hidden", "true");
  for (const [k, v] of [
    ["--x", r.left],
    ["--y", r.top],
    ["--w", r.width],
    ["--h", r.height],
  ]) {
    capa.style.setProperty(k, `${v}px`);
  }
  const libro = icono("libro", "grande");
  libro.dataset.trazo = "1.2";
  const centro = document.createElement("div");
  centro.className = "apertura-centro";
  centro.append(libro);
  for (const [texto, clase] of textos) {
    const p = document.createElement("div");
    p.className = clase;
    p.textContent = texto;
    centro.append(p);
  }
  capa.append(centro);
  document.body.append(capa);
  capa.getBoundingClientRect(); // que arranque desde la tarjeta
  capa.classList.add("abierta");
  animar(libro, APERTURA_MS + 120, 0, 1);
  setTimeout(() => location.assign(a.href), APERTURA_MS);
}

// Al volver atrás desde el lector la página sale de la caché tal cual: se
// quita la tarjeta abierta.
addEventListener("pageshow", () => {
  for (const capa of document.querySelectorAll(".apertura")) capa.remove();
});
