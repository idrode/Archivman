// Iconos minimalistas dibujados en <canvas>: trazo fino, puntas redondas y
// del color del texto (currentColor), así siguen al tema claro u oscuro.
// En HTML: <canvas class="icono" data-icono="libro"></canvas> y pintar().
// Se dibujan en una cuadrícula de 24×24; `t` (0..1) anima los que se mueven.

const PI = Math.PI;

const DIBUJOS = {
  buscar(c) {
    c.arc(10.5, 10.5, 6, 0, 2 * PI);
    c.moveTo(15, 15);
    c.lineTo(20, 20);
  },
  // Libro que se abre: las hojas salen del lomo y una pasa de derecha a izquierda
  libro(c, t) {
    const a = 0.3 + 0.7 * t; // apertura de las tapas
    const ancho = 9 * a;
    for (const lado of [-1, 1]) {
      const x = 12 + lado * ancho;
      c.moveTo(12, 7);
      c.quadraticCurveTo(12 + lado * ancho * 0.5, 4.5, x, 5.5);
      c.lineTo(x, 18);
      c.quadraticCurveTo(12 + lado * ancho * 0.5, 17, 12, 19.5);
    }
    c.moveTo(12, 7);
    c.lineTo(12, 19.5);
    if (t > 0.05 && t < 0.98) {
      // La hoja que pasa: su borde va de la derecha a la izquierda
      const x = 12 + ancho * 0.9 * Math.cos(PI * t);
      c.moveTo(12, 7);
      c.quadraticCurveTo((12 + x) / 2, 4 - 2 * Math.sin(PI * t), x, 6);
      c.lineTo(x, 17.5);
    }
  },
  nota(c) {
    c.moveTo(5, 5.5);
    c.arcTo(5, 4, 6.5, 4, 1.5);
    c.lineTo(17.5, 4);
    c.arcTo(19, 4, 19, 5.5, 1.5);
    c.lineTo(19, 14);
    c.lineTo(13, 20);
    c.lineTo(6.5, 20);
    c.arcTo(5, 20, 5, 18.5, 1.5);
    c.closePath();
    c.moveTo(19, 14);
    c.lineTo(14.5, 14);
    c.arcTo(13, 14, 13, 15.5, 1.5);
    c.lineTo(13, 20);
    c.moveTo(8.5, 8.5);
    c.lineTo(15.5, 8.5);
    c.moveTo(8.5, 11.5);
    c.lineTo(13, 11.5);
  },
  // Hoja de esquema: documento con una línea de circuito
  plano(c) {
    c.moveTo(14, 3.5);
    c.lineTo(7, 3.5);
    c.arcTo(5.5, 3.5, 5.5, 5, 1.5);
    c.lineTo(5.5, 19);
    c.arcTo(5.5, 20.5, 7, 20.5, 1.5);
    c.lineTo(17, 20.5);
    c.arcTo(18.5, 20.5, 18.5, 19, 1.5);
    c.lineTo(18.5, 8);
    c.closePath();
    c.moveTo(14, 3.5);
    c.lineTo(14, 8);
    c.lineTo(18.5, 8);
    c.moveTo(8, 14);
    c.lineTo(9.5, 14);
    c.lineTo(10.5, 12);
    c.lineTo(12, 16);
    c.lineTo(13.5, 12);
    c.lineTo(14.5, 14);
    c.lineTo(16, 14);
  },
  // Hoja de cálculo: rejilla con su cabecera
  tabla(c) {
    c.rect(4, 5, 16, 14);
    c.moveTo(4, 9.5);
    c.lineTo(20, 9.5);
    c.moveTo(4, 14.25);
    c.lineTo(20, 14.25);
    c.moveTo(10, 9.5);
    c.lineTo(10, 19);
  },
  carpeta(c) {
    c.moveTo(3.5, 17.5);
    c.lineTo(3.5, 6.5);
    c.arcTo(3.5, 5, 5, 5, 1.5);
    c.lineTo(9.5, 5);
    c.lineTo(11.5, 7.5);
    c.lineTo(19, 7.5);
    c.arcTo(20.5, 7.5, 20.5, 9, 1.5);
    c.lineTo(20.5, 17.5);
    c.arcTo(20.5, 19, 19, 19, 1.5);
    c.lineTo(5, 19);
    c.arcTo(3.5, 19, 3.5, 17.5, 1.5);
    c.closePath();
  },
  atras(c) {
    c.moveTo(19, 12);
    c.lineTo(5.5, 12);
    c.moveTo(11, 6.5);
    c.lineTo(5.5, 12);
    c.lineTo(11, 17.5);
  },
  // Referencia cruzada: sigue en otra hoja
  salto(c) {
    c.moveTo(6, 5);
    c.lineTo(6, 11);
    c.arcTo(6, 15, 10, 15, 4);
    c.lineTo(18.5, 15);
    c.moveTo(14.5, 11);
    c.lineTo(18.5, 15);
    c.lineTo(14.5, 19);
  },
  abajo(c) {
    c.moveTo(7, 10);
    c.lineTo(12, 15);
    c.lineTo(17, 10);
  },
};

export const reducido = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Dibuja un icono en su canvas; `t` es el momento de la animación (0..1). */
export function dibujar(canvas, t = 1) {
  const dibujo = DIBUJOS[canvas.dataset.icono];
  if (!dibujo) return;
  const tam = canvas.clientWidth || Number(canvas.dataset.tam) || 20;
  const px = Math.round(tam * (window.devicePixelRatio || 1));
  if (canvas.width !== px) {
    canvas.width = px;
    canvas.height = px;
  }
  const c = canvas.getContext("2d");
  c.setTransform(1, 0, 0, 1, 0, 0);
  c.clearRect(0, 0, px, px);
  c.scale(px / 24, px / 24);
  c.strokeStyle = getComputedStyle(canvas).color;
  c.lineWidth = Number(canvas.dataset.trazo) || 1.8;
  c.lineCap = "round";
  c.lineJoin = "round";
  c.beginPath();
  dibujo(c, t);
  c.stroke();
}

/** Canvas de un icono, sin dibujar todavía (se dibuja con pintar()). */
export function icono(nombre, clase = "") {
  const canvas = document.createElement("canvas");
  canvas.className = clase ? `icono ${clase}` : "icono";
  canvas.dataset.icono = nombre;
  canvas.setAttribute("aria-hidden", "true");
  return canvas;
}

/** Dibuja todos los iconos de `raiz` (ya en la página, para saber su color). */
export function pintar(raiz = document) {
  for (const canvas of raiz.querySelectorAll("canvas.icono")) dibujar(canvas);
}

/** Anima un icono de `desde` a `hasta` en `ms`; se resuelve al acabar. */
export function animar(canvas, ms = 600, desde = 0, hasta = 1) {
  return new Promise((listo) => {
    if (reducido()) {
      dibujar(canvas, hasta);
      listo();
      return;
    }
    const inicio = performance.now();
    const paso = (ahora) => {
      const p = Math.min(1, (ahora - inicio) / ms);
      const suave = 1 - (1 - p) ** 3;
      dibujar(canvas, desde + (hasta - desde) * suave);
      if (p < 1) requestAnimationFrame(paso);
      else listo();
    };
    requestAnimationFrame(paso);
  });
}

// Cambio de tema o de densidad de pantalla: se vuelven a dibujar
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => pintar());
addEventListener("resize", () => pintar());
