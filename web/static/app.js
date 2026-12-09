// Búsqueda mientras se escribe; la consulta y la máquina quedan en la URL
// (?q=&m=) para que "atrás" desde el lector vuelva a los mismos resultados.
// La máquina elegida se recuerda en el móvil (localStorage).

const entrada = document.getElementById("q");
const selector = document.getElementById("maquina");
const estado = document.getElementById("estado");
const lista = document.getElementById("resultados");
const RETARDO_MS = 250;
const CLAVE_MAQUINA = "archivman.maquina";

let temporizador = null;
let peticion = null;

const params = new URLSearchParams(location.search);
// Máquina elegida (nombre de carpeta) o "" para todas.
let maquina = params.get("m") ?? localStorage.getItem(CLAVE_MAQUINA) ?? "";

function marcarSelector() {
  selector.value = maquina;
  selector.classList.toggle("elegida", maquina !== "");
}

async function cargarMaquinas() {
  try {
    const resp = await fetch("/api/maquinas");
    const datos = await resp.json();
    for (const m of datos.maquinas || []) {
      const op = document.createElement("option");
      op.value = m;
      op.textContent = m;
      selector.append(op);
    }
  } catch {
    // Sin lista: se busca en todas.
  }
  if (![...selector.options].some((o) => o.value === maquina)) {
    maquina = "";
    localStorage.removeItem(CLAVE_MAQUINA);
  }
  marcarSelector();
}

function rutaPdf(r) {
  const archivo = r.archivo.split("/").map(encodeURIComponent).join("/");
  return `/pdf/${encodeURIComponent(r.maquina)}/${archivo}`;
}

function urlVisor(r, q) {
  const params = new URLSearchParams({ file: rutaPdf(r), q });
  if (maquina) params.set("m", maquina); // para volver a la misma búsqueda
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

  const partes = [cab];
  if (r.titulo || r.ocr) {
    const tit = document.createElement("div");
    tit.className = "titulo";
    tit.textContent = r.titulo || "";
    if (r.ocr) {
      const marca = document.createElement("span");
      marca.className = "ocr";
      marca.textContent = "OCR";
      marca.title = "Página escaneada: texto leído con OCR, puede tener errores";
      tit.append(marca);
    }
    partes.push(tit);
  }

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

  a.append(...partes, arch, frag);
  li.append(a);
  return li;
}

async function buscar(q) {
  const url = new URL(location.href);
  if (q) url.searchParams.set("q", q); else url.searchParams.delete("q");
  if (maquina) url.searchParams.set("m", maquina); else url.searchParams.delete("m");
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
    const resp = await fetch(`/api/buscar?${new URLSearchParams({ q, maquina })}`, {
      signal: peticion.signal,
    });
    const datos = await resp.json();
    if (datos.error) {
      lista.replaceChildren();
      estado.textContent = datos.error;
      return;
    }
    const n = datos.resultados.length;
    const donde = maquina ? ` en ${maquina}` : "";
    estado.textContent =
      n === 0 ? `Sin resultados${donde}.` : n === 1 ? `1 resultado${donde}` : `${n} resultados${donde}`;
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

selector.addEventListener("change", () => {
  maquina = selector.value;
  if (maquina) localStorage.setItem(CLAVE_MAQUINA, maquina);
  else localStorage.removeItem(CLAVE_MAQUINA);
  marcarSelector();
  clearTimeout(temporizador);
  buscar(entrada.value);
});

const inicial = params.get("q") || "";
entrada.value = inicial;
marcarSelector();
// Primero la lista de máquinas: si la guardada ya no existe, se busca en todas.
cargarMaquinas().then(() => {
  if (entrada.value) buscar(entrada.value);
});
