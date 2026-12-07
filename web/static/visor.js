// Se añade al visor de PDF.js: botón para volver y resaltado de lo buscado.
// La página la pone el propio visor con #page=N&zoom=page-width.

const app = window.PDFViewerApplication;
const q = new URLSearchParams(location.search).get("q") || "";
// Página del resultado; se lee antes de que el visor cambie el hash.
const objetivo = Number(new URLSearchParams(location.hash.slice(1)).get("page")) || 1;

// Mismas reglas que la búsqueda: el guion inicial no cuenta (-KM3 = KM3).
function terminos(texto) {
  return (texto.match(/\S+/g) || [])
    .map((t) => t.replace(/^-(?=[\p{L}\p{N}])/u, ""))
    .map((t) => t.replace(/[.,;:]+$/, ""))
    .filter((t) => /[\p{L}\p{N}]/u.test(t));
}

function botonVolver() {
  const a = document.createElement("a");
  a.id = "archivmanVolver";
  a.href = q ? `/?${new URLSearchParams({ q })}` : "/";
  a.textContent = "← Resultados";
  const izquierda = document.getElementById("toolbarViewerLeft");
  izquierda?.prepend(a);
}

async function resaltar() {
  const lista = terminos(q);
  if (!lista.length || !app) return;
  await app.initializedPromise;
  app.eventBus.on(
    "pagesloaded",
    () => {
      app.eventBus.dispatch("find", {
        source: window,
        type: "",
        query: lista,
        caseSensitive: false,
        entireWord: true, // X1:15 no marca X1:150
        highlightAll: true,
        findPrevious: false,
        matchDiacritics: false, // electrovalvula = electroválvula
      });
    },
    { once: true },
  );
  // La búsqueda de PDF.js desplaza la vista a la coincidencia, que puede
  // estar en otra página (p. ej. si se encontró por el nombre de la carpeta).
  // Al terminar, se vuelve a la página del resultado; el resaltado se queda.
  app.eventBus.on(
    "updatefindcontrolstate",
    () => {
      setTimeout(() => {
        if (app.page !== objetivo) app.page = objetivo;
      }, 300);
    },
    { once: true },
  );
}

botonVolver();
resaltar();
