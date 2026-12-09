// Búsqueda mientras se escribe; la consulta, la máquina y el tipo quedan en
// la URL (?q=&m=&t=) para que "atrás" desde el lector vuelva a los mismos
// resultados. La máquina elegida se recuerda en el móvil (localStorage).

const entrada = document.getElementById("q");
const selector = document.getElementById("maquina");
const selectorTipo = document.getElementById("tipo");
const aviso = document.getElementById("aviso");
const estado = document.getElementById("estado");
const lista = document.getElementById("resultados");
const RETARDO_MS = 250;
const CLAVE_MAQUINA = "archivman.maquina";

let temporizador = null;
let peticion = null;

const params = new URLSearchParams(location.search);
// Máquina elegida (nombre de carpeta) o "" para todas.
let maquina = params.get("m") ?? localStorage.getItem(CLAVE_MAQUINA) ?? "";
// Tipo de plano elegido (electrico, hidraulico...) o "" para todos.
let tipo = params.get("t") ?? "";

function marcarSelectores() {
  selector.value = maquina;
  selector.classList.toggle("elegida", maquina !== "");
  selectorTipo.value = tipo;
  selectorTipo.classList.toggle("elegida", tipo !== "");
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

function rutaPdf(r) {
  const archivo = r.archivo.split("/").map(encodeURIComponent).join("/");
  return `/pdf/${encodeURIComponent(r.maquina)}/${archivo}`;
}

// Parámetros para volver a la misma búsqueda desde el lector o la ficha.
function paramsVuelta(q) {
  const p = new URLSearchParams({ q });
  if (maquina) p.set("m", maquina);
  if (tipo) p.set("t", tipo);
  return p;
}

function urlVisor(r, q) {
  const p = paramsVuelta(q);
  p.set("file", rutaPdf(r));
  // Lo encontrado en lugar de lo escrito (sinónimos, erratas), para resaltarlo
  if (r.equivalentes?.length) p.set("e", r.equivalentes.join(" "));
  return `/vendor/pdfjs/web/viewer.html?${p}#page=${r.pagina}&zoom=page-width`;
}

function urlFicha(r, q) {
  return `/ficha/${encodeURIComponent(r.maquina)}?${paramsVuelta(q)}#nota-${r.pagina}`;
}

function etiqueta(texto, clase, titulo) {
  const e = document.createElement("span");
  e.className = clase;
  e.textContent = texto;
  if (titulo) e.title = titulo;
  return e;
}

function tarjeta(r, q) {
  const li = document.createElement("li");
  const a = document.createElement("a");
  a.className = r.nota ? "resultado nota" : "resultado";
  a.href = r.nota ? urlFicha(r, q) : urlVisor(r, q);

  const cab = document.createElement("div");
  cab.className = "cabecera";
  const maq = document.createElement("span");
  maq.className = "maquina";
  maq.textContent = r.maquina;
  const pag = document.createElement("span");
  pag.className = "pagina";
  pag.textContent = r.nota ? "ficha" : `pág. ${r.pagina}`;
  // La hoja del cajetín, que es la que dicen las referencias (//127.05)
  if (r.hoja != null && !r.nota) pag.textContent += ` · hoja ${r.hoja}`;
  cab.append(maq, pag);

  const partes = [cab];
  if (r.titulo || r.ocr || r.tipo) {
    const tit = document.createElement("div");
    tit.className = "titulo";
    tit.textContent = r.titulo || "";
    if (r.tipo) tit.append(etiqueta(r.tipo, "etiqueta"));
    if (r.ocr) {
      tit.append(
        etiqueta("OCR", "ocr", "Página escaneada: texto leído con OCR, puede tener errores"),
      );
    }
    if (!r.titulo) tit.classList.add("sin-texto");
    partes.push(tit);
  }

  if (!r.nota) {
    const arch = document.createElement("div");
    arch.className = "archivo";
    arch.textContent = r.archivo;
    partes.push(arch);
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

  a.append(...partes, frag);
  li.append(a);
  // Referencias cruzadas de lo buscado: abren la hoja a la que llevan,
  // con la referencia resaltada. Fuera del enlace de la tarjeta (no se
  // puede meter un enlace dentro de otro).
  if (r.saltos?.length) li.append(saltos(r));
  return li;
}

function saltos(r) {
  const div = document.createElement("div");
  div.className = "saltos";
  for (const m of r.saltos) {
    const texto = `${m.referencia} → hoja ${m.hoja}`;
    if (m.destino == null) {
      div.append(etiqueta(`${texto} (no está en este PDF)`, "salto sin-destino"));
      continue;
    }
    const a = document.createElement("a");
    a.className = "salto";
    a.href = urlVisor({ ...r, pagina: m.destino, equivalentes: [] }, m.referencia);
    a.textContent = texto;
    a.title = `Hoja ${m.hoja}, columna ${m.columna} (pág. ${m.destino})`;
    div.append(a);
  }
  return div;
}

async function buscar(q) {
  const url = new URL(location.href);
  if (q) url.searchParams.set("q", q); else url.searchParams.delete("q");
  if (maquina) url.searchParams.set("m", maquina); else url.searchParams.delete("m");
  if (tipo) url.searchParams.set("t", tipo); else url.searchParams.delete("t");
  history.replaceState(null, "", url);

  peticion?.abort();
  aviso.textContent = "";
  if (!q.trim()) {
    lista.replaceChildren();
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
    if (datos.error) {
      lista.replaceChildren();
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
marcarSelectores();
// Primero las listas: si la máquina guardada ya no existe, se busca en todas.
cargarMaquinas().then(() => {
  if (entrada.value) buscar(entrada.value);
});
