// Carpetas: /carpeta (las máquinas) y /carpeta/prensa15/puller?q=
// Sin consulta, enseña las subcarpetas, los PDFs y las hojas de cálculo; cada
// uno se abre entero, desde el principio. Al escribir, busca dentro de la carpeta y de sus
// subcarpetas, con las mismas reglas que la búsqueda general.

import { pintar } from "./iconos.js";
import { ondas } from "./movimiento.js";
import { pintarParciales } from "./parciales.js";
import { Resultados, cabecera, codificarRuta, el, urlTabla, urlVisor } from "./tarjetas.js";

const RETARDO_MS = 250;
const ruta = location.pathname
  .replace(/^\/carpeta\/?/, "")
  .split("/")
  .filter(Boolean)
  .map(decodeURIComponent)
  .join("/");
const partes = ruta ? ruta.split("/") : [];
const maquina = partes[0];

const entrada = document.getElementById("q");
const formulario = document.getElementById("busqueda");
const aviso = document.getElementById("aviso");
const parciales = document.getElementById("parciales");
const estado = document.getElementById("estado");
const lista = document.getElementById("resultados");
const resultados = new Resultados(lista);

const urlCarpeta = (r) => (r ? `/carpeta/${codificarRuta(r)}` : "/carpeta");
const cuantos = (n, uno, varios) => `${n} ${n === 1 ? uno : varios}`;

let contenido = null; // lo que da /api/carpeta
let temporizador = null;
let peticion = null;

function cabeceraPagina() {
  const nombre = partes.at(-1) ?? "Máquinas";
  document.getElementById("nombre").append(el("span", "Carpetas", "rotulo"), nombre);
  document.title = `${nombre} · archivman`;
  // Máquinas › prensa15 › puller: cada una se puede tocar, menos la actual
  if (!ruta) return;
  const migas = document.getElementById("migas");
  const pasos = [["Máquinas", ""], ...partes.map((p, i) => [p, partes.slice(0, i + 1).join("/")])];
  pasos.forEach(([texto, r], i) => {
    if (i) migas.append(el("span", "›", "separador"));
    if (r === ruta) {
      const actual = el("span", texto, "miga");
      actual.setAttribute("aria-current", "page");
      migas.append(actual);
    } else {
      const a = el("a", texto, "miga");
      a.href = urlCarpeta(r);
      migas.append(a);
    }
  });
  entrada.placeholder = `Buscar en ${nombre}`;
  entrada.setAttribute("aria-label", `Buscar en ${nombre}`);
  formulario.hidden = false;
}

function tarjetaCarpeta(c) {
  const a = el("a", undefined, "resultado carpeta");
  a.href = urlCarpeta(ruta ? `${ruta}/${c.nombre}` : c.nombre);
  a.append(cabecera("carpeta", c.nombre, cuantos(c.pdfs, "archivo", "archivos")));
  return a;
}

function tarjetaTabla(d) {
  const a = el("a", undefined, "resultado tabla");
  a.href = urlTabla({ maquina, archivo: d.archivo }, new URLSearchParams({ c: ruta }));
  a.append(cabecera("tabla", d.nombre, cuantos(d.paginas, "fila", "filas")));
  return a;
}

function tarjetaPdf(d) {
  const a = el("a", undefined, d.lectura ? "resultado lectura" : "resultado");
  a.href = urlVisor(
    { maquina, archivo: d.archivo, pagina: 1 },
    new URLSearchParams({ c: ruta }),
  );
  a.append(
    cabecera(d.lectura ? "libro" : "plano", d.nombre, cuantos(d.paginas, "pág.", "págs.")),
  );
  if (d.tipo) {
    const tit = el("div", undefined, "titulo sin-texto");
    tit.append(el("span", d.tipo, "etiqueta"));
    a.append(tit);
  }
  return a;
}

function mostrarContenido() {
  resultados.limpiar();
  parciales.replaceChildren();
  aviso.textContent = "";
  if (!contenido) return;
  const tarjetas = [
    ...contenido.subcarpetas.map(tarjetaCarpeta),
    ...contenido.pdfs.map((d) => (d.tabla ? tarjetaTabla(d) : tarjetaPdf(d))),
  ];
  estado.textContent = tarjetas.length ? "" : "No hay ningún archivo.";
  lista.replaceChildren(
    ...tarjetas.map((a, i) => {
      const li = el("li", undefined, "nueva");
      li.style.setProperty("--i", Math.min(i, 8));
      li.append(a);
      return li;
    }),
  );
  pintar(lista);
}

// Al tocar una de las referencias que contienen lo escrito.
function elegir(q) {
  clearTimeout(temporizador);
  entrada.value = q;
  buscar(q);
}

async function buscar(q) {
  const url = new URL(location.href);
  if (q) url.searchParams.set("q", q);
  else url.searchParams.delete("q");
  history.replaceState(null, "", url);

  peticion?.abort();
  if (!q.trim()) {
    mostrarContenido();
    return;
  }
  peticion = new AbortController();
  aviso.textContent = "";
  estado.textContent = "Buscando…";
  try {
    const resp = await fetch(`/api/buscar?${new URLSearchParams({ q, dentro: ruta })}`, {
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
    estado.textContent = n
      ? `${cuantos(n, "resultado", "resultados")} en ${partes.at(-1)}`
      : `Sin resultados en ${partes.at(-1)}.`;
    resultados.mostrar(datos.resultados, q, new URLSearchParams({ c: ruta }));
  } catch (e) {
    if (e.name !== "AbortError") estado.textContent = `Error: ${e.message}`;
  }
}

async function cargar() {
  try {
    const resp = await fetch(`/api/carpeta?${new URLSearchParams({ ruta })}`);
    if (resp.status === 404) {
      estado.textContent = `No existe la carpeta ${ruta}.`;
      formulario.hidden = true;
      return;
    }
    if (!resp.ok) throw new Error(await resp.text());
    contenido = await resp.json();
    // Si ya se está buscando, la lista se enseña al borrar la consulta
    if (!entrada.value.trim()) mostrarContenido();
  } catch (e) {
    estado.textContent = `Error: ${e.message}`;
  }
}

entrada.addEventListener("input", () => {
  clearTimeout(temporizador);
  temporizador = setTimeout(() => buscar(entrada.value), RETARDO_MS);
});
formulario.addEventListener("submit", (e) => {
  e.preventDefault();
  clearTimeout(temporizador);
  entrada.blur(); // cierra el teclado para ver los resultados
  buscar(entrada.value);
});

cabeceraPagina();
entrada.value = (ruta && new URLSearchParams(location.search).get("q")) || "";
pintar();
ondas();
cargar();
if (entrada.value) buscar(entrada.value);
