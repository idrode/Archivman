// Búsqueda mientras se escribe; la consulta queda en la URL (?q=) para que
// "atrás" desde el lector vuelva a los mismos resultados.

const entrada = document.getElementById("q");
const estado = document.getElementById("estado");
const lista = document.getElementById("resultados");
const RETARDO_MS = 250;

let temporizador = null;
let peticion = null;

function rutaPdf(r) {
  const archivo = r.archivo.split("/").map(encodeURIComponent).join("/");
  return `/pdf/${encodeURIComponent(r.maquina)}/${archivo}`;
}

function urlVisor(r, q) {
  const params = new URLSearchParams({ file: rutaPdf(r), q });
  return `/vendor/pdfjs/web/viewer.html?${params}#page=${r.pagina}&zoom=page-width`;
}

function tarjeta(r, q) {
  const li = document.createElement("li");
  const a = document.createElement("a");
  a.className = "resultado";
  a.href = urlVisor(r, q);

  const cab = document.createElement("div");
  cab.className = "cabecera";
  const maq = document.createElement("span");
  maq.className = "maquina";
  maq.textContent = r.maquina;
  const pag = document.createElement("span");
  pag.className = "pagina";
  pag.textContent = `pág. ${r.pagina}`;
  cab.append(maq, pag);

  const arch = document.createElement("div");
  arch.className = "archivo";
  arch.textContent = r.archivo;

  const frag = document.createElement("p");
  frag.className = "fragmento";
  for (const t of r.fragmento) {
    if (t.resaltado) {
      const m = document.createElement("mark");
      m.textContent = t.texto;
      frag.append(m);
    } else {
      frag.append(document.createTextNode(t.texto));
    }
  }

  a.append(cab, arch, frag);
  li.append(a);
  return li;
}

async function buscar(q) {
  const url = new URL(location.href);
  if (q) url.searchParams.set("q", q); else url.searchParams.delete("q");
  history.replaceState(null, "", url);

  peticion?.abort();
  if (!q.trim()) {
    lista.replaceChildren();
    estado.textContent = "";
    return;
  }
  peticion = new AbortController();
  estado.textContent = "Buscando…";
  try {
    const resp = await fetch(`/api/buscar?${new URLSearchParams({ q })}`, {
      signal: peticion.signal,
    });
    const datos = await resp.json();
    if (datos.error) {
      lista.replaceChildren();
      estado.textContent = datos.error;
      return;
    }
    const n = datos.resultados.length;
    estado.textContent = n === 0 ? "Sin resultados." : n === 1 ? "1 resultado" : `${n} resultados`;
    lista.replaceChildren(...datos.resultados.map((r) => tarjeta(r, q)));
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

const inicial = new URLSearchParams(location.search).get("q") || "";
if (inicial) {
  entrada.value = inicial;
  buscar(inicial);
}
