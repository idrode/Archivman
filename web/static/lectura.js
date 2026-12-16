// Documentos de funcionamiento de una máquina: /lectura/<carpeta>?q=&m=&t=
// Lista los PDF de las carpetas lectura/ de la máquina (/api/lectura); cada uno se abre a
// pantalla completa y entra en el lector desde la primera página.

import { animar, icono, pintar } from "./iconos.js";
import { abrirTarjeta, ondas } from "./movimiento.js";
import { paramsVuelta, urlVisor, urlVuelta } from "./tarjetas.js";

const params = new URLSearchParams(location.search);
const maquina = decodeURIComponent(location.pathname.replace(/^\/lectura\//, ""));
const lista = document.getElementById("resultados");
const estado = document.getElementById("estado");

function el(etiqueta, texto, clase) {
  const e = document.createElement(etiqueta);
  if (texto !== undefined) e.textContent = texto;
  if (clase) e.className = clase;
  return e;
}

// Volver a la misma búsqueda (o a la carpeta en la que se buscaba)
const vuelta = paramsVuelta(params);
document.getElementById("volver").href = urlVuelta(params);
document.getElementById("nombre").append(el("span", "Funcionamiento", "rotulo"), maquina);
document.title = `Funcionamiento ${maquina} · archivman`;

function tarjeta(d, i) {
  // Sin la carpeta lectura/, que la llevan todos (puller/lectura/x.pdf → puller/x.pdf)
  const nombre = d.archivo.replace(/(^|\/)lecturas?\//i, "$1");
  const paginas = d.paginas === 1 ? "1 pág." : `${d.paginas} págs.`;
  const a = el("a", undefined, "resultado lectura");
  a.href = urlVisor({ maquina, archivo: d.archivo, pagina: 1 }, vuelta);
  a.addEventListener("click", (e) =>
    abrirTarjeta(a, e, [
      ["Funcionamiento", "rotulo"],
      [nombre, "nombre"],
      [`${maquina} · ${paginas}`, "detalle"],
    ]),
  );
  const insignia = el("span", undefined, "insignia");
  insignia.append(icono("libro"));
  const cab = el("div", undefined, "cabecera");
  cab.append(insignia, el("span", nombre, "maquina"), el("span", paginas, "pagina"));
  a.append(cab);
  const li = el("li", undefined, "nueva");
  li.style.setProperty("--i", Math.min(i, 8));
  li.append(a);
  return li;
}

async function cargar() {
  try {
    const resp = await fetch(`/api/lectura?${new URLSearchParams({ maquina })}`);
    if (resp.status === 404) {
      estado.textContent = `No existe la máquina ${maquina}.`;
      return;
    }
    if (!resp.ok) throw new Error(await resp.text());
    const datos = await resp.json();
    estado.textContent = datos.documentos.length
      ? ""
      : `${maquina} no tiene documentos de funcionamiento (carpeta lectura/ o lecturas/).`;
    lista.replaceChildren(...datos.documentos.map(tarjeta));
    pintar(lista);
    for (const c of lista.querySelectorAll(".insignia canvas")) animar(c, 800);
  } catch (e) {
    estado.textContent = `Error: ${e.message}`;
  }
}

pintar();
ondas();
cargar();
