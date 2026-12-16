// Búsqueda mientras se escribe; la consulta, la máquina y el tipo quedan en
// la URL (?q=&m=&t=) para que "atrás" desde el lector vuelva a los mismos
// resultados. La máquina elegida se recuerda en el móvil (localStorage).

import { animar, pintar } from "./iconos.js";
import { ondas } from "./movimiento.js";
import { pintarParciales } from "./parciales.js";
import { Resultados } from "./tarjetas.js";

const entrada = document.getElementById("q");
const selector = document.getElementById("maquina");
const selectorTipo = document.getElementById("tipo");
const aviso = document.getElementById("aviso");
const parciales = document.getElementById("parciales");
const estado = document.getElementById("estado");
const enlaceLectura = document.getElementById("funcionamiento");
const enlaceCarpetas = document.getElementById("carpetas");
const resultados = new Resultados(document.getElementById("resultados"));
const RETARDO_MS = 250;
const CLAVE_MAQUINA = "archivman.maquina";

let temporizador = null;
let peticion = null;

const params = new URLSearchParams(location.search);
// Máquina elegida (nombre de carpeta) o "" para todas.
let maquina = params.get("m") ?? localStorage.getItem(CLAVE_MAQUINA) ?? "";
// Tipo de plano elegido (electrico, hidraulico...) o "" para todos.
let tipo = params.get("t") ?? "";
// Máquinas con documentos de funcionamiento (carpeta lectura/).
const conLectura = new Set();

function marcarSelectores() {
  selector.value = maquina;
  selector.classList.toggle("elegida", maquina !== "");
  selectorTipo.value = tipo;
  selectorTipo.classList.toggle("elegida", tipo !== "");
  actualizarEnlaces();
}

// «Carpetas»: las de la máquina elegida o, sin ninguna, todas las máquinas.
// «Funcionamiento»: con una máquina elegida que tenga documentos. Al
// aparecer, su libro se abre.
function actualizarEnlaces() {
  enlaceCarpetas.href = maquina ? `/carpeta/${encodeURIComponent(maquina)}` : "/carpeta";
  const estaba = !enlaceLectura.hidden;
  enlaceLectura.hidden = !conLectura.has(maquina);
  if (enlaceLectura.hidden) return;
  const vuelta = paramsVuelta();
  vuelta.set("q", entrada.value);
  enlaceLectura.href = `/lectura/${encodeURIComponent(maquina)}?${vuelta}`;
  if (!estaba) animar(enlaceLectura.querySelector("canvas.icono"), 700);
}

function opcion(valor, texto) {
  const op = document.createElement("option");
  op.value = valor;
  op.textContent = texto;
  return op;
}

async function cargarMaquinas() {
  try {
    const resp = await fetch("/api/maquinas");
    const datos = await resp.json();
    for (const m of datos.maquinas || []) {
      // Los alias de la ficha, para reconocer la máquina por otro nombre
      const texto = m.alias?.length ? `${m.carpeta} · ${m.alias.join(", ")}` : m.carpeta;
      selector.append(opcion(m.carpeta, texto));
      if (m.lectura > 0) conLectura.add(m.carpeta);
    }
    for (const t of datos.tipos || []) selectorTipo.append(opcion(t.clave, t.nombre));
  } catch {
    // Sin lista: se busca en todas.
  }
  if (![...selector.options].some((o) => o.value === maquina)) {
    maquina = "";
    localStorage.removeItem(CLAVE_MAQUINA);
  }
  if (![...selectorTipo.options].some((o) => o.value === tipo)) tipo = "";
  marcarSelectores();
}

// Al tocar una de las referencias que contienen lo escrito.
function elegir(q) {
  clearTimeout(temporizador);
  entrada.value = q;
  buscar(q);
}

// Para volver a la misma búsqueda desde el lector o la ficha.
function paramsVuelta() {
  const p = new URLSearchParams();
  if (maquina) p.set("m", maquina);
  if (tipo) p.set("t", tipo);
  return p;
}

async function buscar(q) {
  const url = new URL(location.href);
  if (q) url.searchParams.set("q", q); else url.searchParams.delete("q");
  if (maquina) url.searchParams.set("m", maquina); else url.searchParams.delete("m");
  if (tipo) url.searchParams.set("t", tipo); else url.searchParams.delete("t");
  history.replaceState(null, "", url);
  actualizarEnlaces();

  peticion?.abort();
  aviso.textContent = "";
  if (!q.trim()) {
    parciales.replaceChildren();
    resultados.limpiar();
    estado.textContent = "";
    return;
  }
  peticion = new AbortController();
  estado.textContent = "Buscando…";
  try {
    const resp = await fetch(`/api/buscar?${new URLSearchParams({ q, maquina, tipo })}`, {
      signal: peticion.signal,
    });
    const datos = await resp.json();
    pintarParciales(parciales, datos.parciales, q, elegir);
    if (datos.error) {
      resultados.limpiar();
      estado.textContent = datos.error;
      return;
    }
    aviso.textContent = datos.aviso || "";
    const n = datos.resultados.length;
    const donde = [maquina && ` en ${maquina}`, tipo && ` (${selectorTipo.selectedOptions[0]?.textContent})`]
      .filter(Boolean)
      .join("");
    estado.textContent =
      n === 0 ? `Sin resultados${donde}.` : n === 1 ? `1 resultado${donde}` : `${n} resultados${donde}`;
    resultados.mostrar(datos.resultados, q, paramsVuelta());
  } catch (e) {
    if (e.name !== "AbortError") estado.textContent = `Error: ${e.message}`;
  }
}

entrada.addEventListener("input", () => {
  clearTimeout(temporizador);
  temporizador = setTimeout(() => buscar(entrada.value), RETARDO_MS);
});

document.getElementById("formulario").addEventListener("submit", (e) => {
  e.preventDefault();
  clearTimeout(temporizador);
  entrada.blur(); // cierra el teclado para ver los resultados
  buscar(entrada.value);
});

selector.addEventListener("change", () => {
  maquina = selector.value;
  if (maquina) localStorage.setItem(CLAVE_MAQUINA, maquina);
  else localStorage.removeItem(CLAVE_MAQUINA);
  marcarSelectores();
  clearTimeout(temporizador);
  buscar(entrada.value);
});

selectorTipo.addEventListener("change", () => {
  tipo = selectorTipo.value;
  marcarSelectores();
  clearTimeout(temporizador);
  buscar(entrada.value);
});

const inicial = params.get("q") || "";
entrada.value = inicial;
pintar();
ondas();
marcarSelectores();
// Primero las listas: si la máquina guardada ya no existe, se busca en todas.
cargarMaquinas().then(() => {
  if (entrada.value) buscar(entrada.value);
});
