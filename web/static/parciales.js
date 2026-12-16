// Trozos de referencias y palabras: si lo escrito no sale entero en los
// planos (KM3), se enseña lo que lo contiene (11KM3, 12KM3) para elegir. Lo
// usan la búsqueda general, la de una carpeta y la de dentro de un PDF.

const normalizar = (t) =>
  t
    .toLowerCase()
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .replace(/^-+/, "")
    .replace(/[^\p{L}\p{N}]+$/u, "");

/** La consulta con esa palabra cambiada: «motor KM3» -> «motor 11KM3». */
function sustituir(consulta, escrita, elegida) {
  const buscada = normalizar(escrita);
  let hecho = false;
  const nueva = consulta.replace(/\S+/g, (palabra) => {
    if (hecho || normalizar(palabra) !== buscada) return palabra;
    hecho = true;
    return elegida;
  });
  return hecho ? nueva : elegida;
}

/**
 * Pinta en `caja` una fila por trozo; vacía si no hay. `elegir` recibe la
 * consulta con lo que se ha tocado en lugar del trozo.
 */
export function pintarParciales(caja, parciales, consulta, elegir) {
  caja.replaceChildren(
    ...(parciales || []).map((p) => {
      const fila = document.createElement("div");
      fila.className = "parcial";
      const rotulo = document.createElement("span");
      rotulo.textContent = `«${p.escrita}» en:`;
      fila.append(rotulo);
      for (const t of p.encontradas) {
        const b = document.createElement("button");
        b.type = "button";
        b.textContent = t;
        b.addEventListener("click", () => elegir(sustituir(consulta, p.escrita, t)));
        fila.append(b);
      }
      if (p.mas) {
        const mas = document.createElement("span");
        mas.textContent = `y ${p.mas} más`;
        fila.append(mas);
      }
      return fila;
    }),
  );
}
