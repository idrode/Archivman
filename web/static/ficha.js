// Ficha entera de una máquina: /ficha/<carpeta>?q=&m=&t=#nota-N
// El servidor la da ya troceada (/api/ficha); aquí solo se pinta, siempre
// como texto (nunca HTML de la ficha). La nota del resultado va marcada.

import { animar, pintar as pintarIconos } from "./iconos.js";
import { ondas } from "./movimiento.js";

const params = new URLSearchParams(location.search);
const maquina = decodeURIComponent(location.pathname.replace(/^\/ficha\//, ""));
const contenedor = document.getElementById("ficha");
const estado = document.getElementById("estado");

// Volver a la misma búsqueda
const vuelta = new URLSearchParams();
for (const k of ["q", "m", "t"]) if (params.get(k)) vuelta.set(k, params.get(k));
document.getElementById("volver").href = vuelta.size ? `/?${vuelta}` : "/";
document.getElementById("nombre").append(el("span", "Ficha", "rotulo"), maquina);
document.title = `Ficha ${maquina} · archivman`;

function el(etiqueta, texto, clase) {
  const e = document.createElement(etiqueta);
  if (texto !== undefined) e.textContent = texto;
  if (clase) e.className = clase;
  return e;
}

function pintar(bloques) {
  let lista = null; // <ul> abierto para notas seguidas
  for (const b of bloques) {
    if (b.clase !== "nota") lista = null;
    switch (b.clase) {
      case "titulo":
        contenedor.append(el("h1", b.texto));
        break;
      case "seccion":
        contenedor.append(el("h2", b.texto));
        break;
      case "alias":
        contenedor.append(el("p", `Alias: ${b.alias.join(", ")}`, "dato"));
        break;
      case "tipo":
        contenedor.append(el("p", `Tipo de ${b.archivo}: ${b.tipo}`, "dato"));
        break;
      case "nota": {
        if (!lista) {
          lista = el("ul");
          contenedor.append(lista);
        }
        const li = el("li", b.texto);
        li.id = `nota-${b.n}`;
        lista.append(li);
        break;
      }
      default:
        contenedor.append(el("p", b.texto));
    }
  }
}

function marcarElegida() {
  const elegida = location.hash && document.getElementById(location.hash.slice(1));
  for (const li of contenedor.querySelectorAll("li.elegida")) li.classList.remove("elegida");
  if (elegida) {
    elegida.classList.add("elegida");
    elegida.scrollIntoView({ block: "center" });
  }
}

async function cargar() {
  try {
    const resp = await fetch(`/api/ficha?${new URLSearchParams({ maquina })}`);
    if (resp.status === 404) {
      estado.textContent = `${maquina} no tiene ficha.`;
      return;
    }
    if (!resp.ok) throw new Error(await resp.text());
    const datos = await resp.json();
    estado.textContent = "";
    pintar(datos.bloques);
    marcarElegida();
  } catch (e) {
    estado.textContent = `Error: ${e.message}`;
  }
}

// «Funcionamiento» si la máquina tiene documentos en lectura/
async function enlaceLectura() {
  try {
    const resp = await fetch(`/api/lectura?${new URLSearchParams({ maquina })}`);
    if (!resp.ok) return;
    const datos = await resp.json();
    if (!datos.documentos.length) return;
    const a = document.getElementById("funcionamiento");
    a.href = `/lectura/${encodeURIComponent(maquina)}${vuelta.size ? `?${vuelta}` : ""}`;
    a.hidden = false;
    animar(a.querySelector("canvas.icono"), 700);
  } catch {
    // Sin enlace
  }
}

window.addEventListener("hashchange", marcarElegida);
pintarIconos();
ondas();
cargar();
enlaceLectura();
