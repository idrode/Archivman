// Hoja de cálculo: /tabla/<máquina>/<archivo>?h=<hoja>&q=&e=&m=&t=&c=#fila-N
// El servidor la da ya leída (/api/tabla); aquí solo se pinta, siempre como
// texto. La fila del resultado va elegida, lo buscado marcado, y ◀ ▶ llevan a
// las demás filas que lo tienen. La lupa busca en todas las hojas del libro
// (buscador.js); al tocar un resultado se va a su fila, y ↩ vuelve a donde se
// estaba. La dirección sigue llevando la búsqueda de la que se vino, para que
// «← Buscar» vuelva a ella.

import { crearBuscador, lupa } from "./buscador.js";
import { pintar as pintarIconos } from "./iconos.js";
import { ondas } from "./movimiento.js";
import { el, urlVuelta } from "./tarjetas.js";

const params = new URLSearchParams(location.search);
const [maquina, ...resto] = location.pathname
  .replace(/^\/tabla\//, "")
  .split("/")
  .map(decodeURIComponent);
const archivo = resto.join("/");

const estado = document.getElementById("estado");
const marco = document.getElementById("marco");
const tabla = document.getElementById("tabla");
const chips = document.getElementById("hojas");
const barra = document.getElementById("encontradas");
const cuenta = document.getElementById("cuenta");
const anterior = document.getElementById("anterior");
const siguiente = document.getElementById("siguiente");

let encontradas = []; // filas (<tr>) con lo buscado
let actual = -1; // la elegida, en `encontradas`
let peticion = null;
let hojaActual = "";
// Lo que se marca: lo que se buscó antes de entrar o, tras usar la lupa, eso.
// `filas`: claves de las que encontró la lupa, para que ◀ ▶ pasen justo por
// las de su lista; null: las que marque el servidor.
let consulta = { q: params.get("q") || "", e: params.get("e") || "", filas: null };
const pila = []; // dónde se estaba antes de cada salto de la lupa

const clave = (hoja, fila) => JSON.stringify([hoja, fila]);
const vuelta = document.getElementById("vuelta");

document.getElementById("volver").href = urlVuelta(params);
document.getElementById("nombre").append(el("span", maquina, "rotulo"), resto.at(-1) ?? "");
document.title = `${resto.at(-1) ?? "Tabla"} · archivman`;

function pintarHojas(hojas, elegida) {
  chips.hidden = hojas.length < 2;
  chips.replaceChildren(
    ...hojas.map((nombre) => {
      const b = el("button", nombre);
      b.type = "button";
      b.setAttribute("aria-pressed", String(nombre === elegida));
      b.addEventListener("click", () => {
        if (b.getAttribute("aria-pressed") !== "true") cargar(nombre, null);
      });
      return b;
    }),
  );
  chips.querySelector('[aria-pressed="true"]')?.scrollIntoView({ inline: "center", block: "nearest" });
}

function pintarFilas(filas) {
  const columnas = filas.reduce((n, f) => Math.max(n, f.celdas.length), 0);
  encontradas = [];
  const trs = filas.map((f) => {
    const tr = el("tr");
    tr.id = `fila-${f.n}`;
    const numero = el("th", String(f.n), "numero");
    numero.scope = "row";
    tr.append(numero);
    const vale = !consulta.filas || consulta.filas.has(clave(hojaActual, f.n));
    const marcas = new Set(vale ? f.marcas : []);
    const escritas = f.celdas.filter(Boolean).length;
    if (f.cabecera) tr.className = "encabezado"; // «cabecera» es la de las tarjetas
    else if (escritas === 1 && columnas > 1) tr.className = "apartado";
    for (let i = 0; i < columnas; i++) {
      const celda = el(f.cabecera ? "th" : "td", f.celdas[i] ?? "");
      if (f.cabecera) celda.scope = "col";
      if (marcas.has(i)) celda.className = "marcada";
      tr.append(celda);
      // Un título ocupa hasta el final: no ensancha su columna
      if (tr.className === "apartado" && f.celdas[i]) {
        celda.colSpan = columnas - i;
        break;
      }
    }
    if (marcas.size) encontradas.push(tr);
    return tr;
  });
  tabla.replaceChildren(...trs);
}

/** Lleva la fila al centro y, a lo ancho, la celda marcada a la vista. */
function elegir(tr) {
  tabla.querySelector("tr.elegida")?.classList.remove("elegida");
  actual = encontradas.indexOf(tr);
  barra.hidden = encontradas.length === 0;
  const n = encontradas.length;
  cuenta.textContent = actual < 0 ? `${n} ${n === 1 ? "fila" : "filas"}` : `${actual + 1} de ${n}`;
  anterior.disabled = siguiente.disabled = n === 0 || (n === 1 && actual === 0);
  if (!tr) return;
  tr.classList.add("elegida");
  const m = marco.getBoundingClientRect();
  const r = tr.getBoundingClientRect();
  marco.scrollTop += r.top - m.top - (m.height - r.height) / 2;
  const celda = tr.querySelector(".marcada")?.getBoundingClientRect();
  const fijo = tr.firstElementChild.getBoundingClientRect().width;
  if (celda && (celda.right > m.right || celda.left < m.left + fijo)) {
    marco.scrollLeft += celda.left - m.left - fijo - 12;
  }
}

function mover(paso) {
  const n = encontradas.length;
  if (!n) return;
  // Sin ninguna elegida, ▶ va a la primera y ◀ a la última
  const desde = actual < 0 && paso < 0 ? 0 : actual;
  elegir(encontradas[(desde + paso + n) % n]);
}

function pintarVuelta() {
  vuelta.hidden = !pila.length;
  vuelta.textContent = pila.length > 1 ? `↩ ${pila.length}` : "↩";
}

/** A una fila encontrada con la lupa, guardando dónde se está. */
function saltar(r, { texto, resultados, completo }) {
  const elegida = tabla.querySelector("tr.elegida");
  pila.push({
    hoja: hojaActual,
    fila: elegida ? Number(elegida.id.replace("fila-", "")) : null,
    consulta,
    top: marco.scrollTop,
    left: marco.scrollLeft,
  });
  pintarVuelta();
  consulta = {
    q: texto,
    e: [...new Set(resultados.flatMap((x) => x.equivalentes || []))].join(" "),
    // Con más filas de las que caben en la lista no se sabe cuáles faltan
    filas: completo ? new Set(resultados.map((x) => clave(x.tabla, x.pagina))) : null,
  };
  cargar(r.tabla, r.pagina);
}

function volverDelSalto() {
  const antes = pila.pop();
  if (!antes) return;
  pintarVuelta();
  consulta = antes.consulta;
  cargar(antes.hoja, antes.fila, antes);
}

/**
 * `fila`: número de la fila a la que ir; null: la primera con lo buscado.
 * `posicion` (al volver de un salto): deja la vista como estaba.
 */
async function cargar(hoja, fila, posicion) {
  peticion?.abort();
  const mia = (peticion = new AbortController());
  estado.textContent = "Cargando…";
  try {
    const resp = await fetch(
      `/api/tabla?${new URLSearchParams({
        maquina,
        archivo,
        hoja,
        q: consulta.q,
        e: consulta.e,
      })}`,
      { signal: mia.signal },
    );
    if (resp.status === 404) {
      estado.textContent = `No existe la tabla ${archivo}.`;
      return;
    }
    if (!resp.ok) throw new Error(await resp.text());
    const datos = await resp.json();
    estado.textContent = datos.filas.length ? "" : "No hay nada escrito en esta tabla.";
    hojaActual = datos.hoja;
    pintarHojas(datos.hojas, datos.hoja);
    pintarFilas(datos.filas);
    marco.scrollTo(0, 0);
    const pedida = fila && document.getElementById(`fila-${fila}`);
    elegir(pedida || (posicion ? undefined : encontradas[0]));
    if (posicion) marco.scrollTo(posicion.left, posicion.top);
    // Para que recargar deje la misma hoja y fila
    const url = new URL(location.href);
    url.searchParams.set("h", datos.hoja);
    url.hash = fila ? `fila-${fila}` : "";
    history.replaceState(null, "", url);
  } catch (e) {
    if (e.name !== "AbortError") estado.textContent = `Error: ${e.message}`;
  }
}

anterior.addEventListener("click", () => mover(-1));
siguiente.addEventListener("click", () => mover(1));
vuelta.addEventListener("click", volverDelSalto);
const botonLupa = document.getElementById("lupa");
botonLupa.append(lupa());
botonLupa.addEventListener(
  "click",
  crearBuscador({
    titulo: "Buscar en esta tabla",
    nada: "No sale en esta tabla.",
    cosas: ["fila", "filas"],
    dentro: () => `${maquina}/${archivo}`,
    rotulo: (r) => `hoja «${r.tabla}» · fila ${r.pagina}`,
    elegir: saltar,
  }),
);
pintarIconos();
ondas();
cargar(params.get("h") || "", Number(location.hash.replace("#fila-", "")) || null);
