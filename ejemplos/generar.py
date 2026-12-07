#!/usr/bin/env python3
"""Genera esquemas de EJEMPLO, totalmente inventados, con aspecto de plano real.

A3 apaisado, marco con columnas 1-8 y filas A-F, cajetín, símbolos eléctricos
(IEC 60617 simplificado) e hidráulicos (ISO 1219 simplificado), referencias
pequeñas y referencias cruzadas en formato /hoja.columna.

No contiene datos de ninguna empresa real. Solo usa la librería estándar.
Uso: python3 ejemplos/generar.py   (escribe en ejemplos/<maquina>/)
"""

import math
import zlib
from pathlib import Path

RAIZ = Path(__file__).resolve().parent
MM = 72 / 25.4
ANCHO, ALTO = 420.0, 297.0  # A3 apaisado, en mm

AVISO = "EJEMPLO FICTICIO - DATOS INVENTADOS"
FECHA = "2026-12-07"


# ---------------------------------------------------------------------------
# Lienzo: dibujo en mm con origen ARRIBA a la izquierda
# ---------------------------------------------------------------------------

def _esc(texto: str) -> bytes:
    datos = texto.encode("cp1252")
    return datos.replace(b"\\", b"\\\\").replace(b"(", b"\\(").replace(b")", b"\\)")


def _n(v: float) -> str:
    return f"{v:.2f}".rstrip("0").rstrip(".")


class Lienzo:
    def __init__(self):
        self.ops: list[str] = ["1 J 1 j"]
        self._grosor = None
        self._discontinua = False

    # coordenadas PDF
    @staticmethod
    def _p(x: float, y: float) -> str:
        return f"{_n(x * MM)} {_n((ALTO - y) * MM)}"

    def grosor(self, mm: float):
        if mm != self._grosor:
            self.ops.append(f"{_n(mm * MM)} w")
            self._grosor = mm

    def discontinua(self, si: bool = True):
        if si != self._discontinua:
            self.ops.append("[4 3] 0 d" if si else "[] 0 d")
            self._discontinua = si

    def linea(self, x1, y1, x2, y2, g=0.25, disc=False):
        self.grosor(g)
        self.discontinua(disc)
        self.ops.append(f"{self._p(x1, y1)} m {self._p(x2, y2)} l S")

    def polilinea(self, puntos, g=0.25, cerrar=False, relleno=False, disc=False):
        self.grosor(g)
        self.discontinua(disc)
        partes = [f"{self._p(*puntos[0])} m"]
        partes += [f"{self._p(*p)} l" for p in puntos[1:]]
        partes.append("b" if relleno and cerrar else ("f" if relleno else ("s" if cerrar else "S")))
        self.ops.append(" ".join(partes))

    def rect(self, x, y, w, h, g=0.25, relleno=None, disc=False):
        self.grosor(g)
        self.discontinua(disc)
        if relleno is not None:
            self.ops.append(f"{relleno} g {self._p(x, y + h)} {_n(w * MM)} {_n(h * MM)} re B 0 g")
        else:
            self.ops.append(f"{self._p(x, y + h)} {_n(w * MM)} {_n(h * MM)} re S")

    def circulo(self, cx, cy, r, g=0.25, relleno=False):
        self.grosor(g)
        self.discontinua(False)
        k = 0.5523 * r
        p = self._p
        self.ops.append(
            f"{p(cx + r, cy)} m "
            f"{p(cx + r, cy - k)} {p(cx + k, cy - r)} {p(cx, cy - r)} c "
            f"{p(cx - k, cy - r)} {p(cx - r, cy - k)} {p(cx - r, cy)} c "
            f"{p(cx - r, cy + k)} {p(cx - k, cy + r)} {p(cx, cy + r)} c "
            f"{p(cx + k, cy + r)} {p(cx + r, cy + k)} {p(cx + r, cy)} c "
            + ("b" if relleno else "s")
        )

    def punto(self, x, y, r=0.6):
        self.circulo(x, y, r, relleno=True)

    def texto(self, x, y, s, tam=2.2, negrita=False, ancla="i", rot=0):
        """tam en mm de altura de letra; ancla i/c/d (izquierda/centro/derecha)."""
        pt = tam * MM * 1.35
        ancho = len(s) * pt * 0.52 / MM
        if ancla == "c":
            dx = -ancho / 2
        elif ancla == "d":
            dx = -ancho
        else:
            dx = 0
        fuente = "F2" if negrita else "F1"
        if rot == 90:
            tx, ty = x, y - dx
            matriz = f"0 1 -1 0 {self._p(tx, ty)}"
        else:
            matriz = f"1 0 0 1 {self._p(x + dx, y)}"
        self.ops.append(f"BT /{fuente} {_n(pt)} Tf {matriz} Tm ({_esc(s).decode('latin-1')}) Tj ET")

    def flecha(self, x1, y1, x2, y2, g=0.25, punta=2.0):
        self.linea(x1, y1, x2, y2, g)
        ang = math.atan2(y2 - y1, x2 - x1)
        a1 = (x2 - punta * math.cos(ang - 0.35), y2 - punta * math.sin(ang - 0.35))
        a2 = (x2 - punta * math.cos(ang + 0.35), y2 - punta * math.sin(ang + 0.35))
        self.polilinea([(x2, y2), a1, a2], cerrar=True, relleno=True, g=0.1)

    def zigzag(self, x1, y1, x2, y2, n=5, amp=1.2):
        """Muelle entre dos puntos."""
        largo = math.hypot(x2 - x1, y2 - y1)
        ux, uy = (x2 - x1) / largo, (y2 - y1) / largo
        px, py = -uy, ux
        pts = [(x1, y1)]
        for i in range(1, 2 * n):
            t = i / (2 * n)
            s = amp if i % 2 else -amp
            pts.append((x1 + ux * largo * t + px * s, y1 + uy * largo * t + py * s))
        pts.append((x2, y2))
        self.polilinea(pts, g=0.2)

    def contenido(self) -> bytes:
        return "\n".join(self.ops).encode("latin-1")


# ---------------------------------------------------------------------------
# Marco, columnas y cajetín
# ---------------------------------------------------------------------------

X0, X1 = 10.0, 410.0
Y0, Y1 = 10.0, 287.0
CAJETIN = 24.0
Y_DIBUJO = Y1 - CAJETIN  # límite inferior de la zona de dibujo
COL = (X1 - X0) / 8


def col_x(columna: float) -> float:
    """Centro de la columna (1..8); admite fracciones."""
    return X0 + (columna - 0.5) * COL


def marco(c: Lienzo, maquina: dict, tipo: str, hoja: int, total: int, titulo: str):
    c.rect(5, 5, ANCHO - 10, ALTO - 10, g=0.5)
    c.rect(X0, Y0, X1 - X0, Y1 - Y0, g=0.5)
    for i in range(8):
        x = X0 + i * COL
        if i:
            c.linea(x, 5, x, Y0, g=0.25)
            c.linea(x, Y_DIBUJO, x, Y_DIBUJO, g=0.25)
        c.texto(x + COL / 2, 8.6, str(i + 1), tam=2.4, ancla="c")
    filas = "ABCDEF"
    alto_fila = (Y_DIBUJO - Y0) / len(filas)
    for i, f in enumerate(filas):
        y = Y0 + i * alto_fila
        if i:
            c.linea(5, y, X0, y)
            c.linea(X1, y, ANCHO - 5, y)
        c.texto(6.6, y + alto_fila / 2 + 1, f, tam=2.4)
        c.texto(411.6, y + alto_fila / 2 + 1, f, tam=2.4)

    # Cajetín
    y = Y_DIBUJO
    c.rect(X0, y, X1 - X0, CAJETIN, g=0.5)
    cortes = [X0, 85, 205, 300, 360, X1]
    for x in cortes[1:-1]:
        c.linea(x, y, x, Y1, g=0.35)
    c.texto(X0 + 3, y + 7, AVISO, tam=2.4, negrita=True)
    c.texto(X0 + 3, y + 13, "Sin relación con equipos reales.", tam=1.8)
    c.texto(X0 + 3, y + 18, "Dibujado: archivman/generar.py", tam=1.8)
    c.texto(X0 + 3, y + 22, f"Fecha: {FECHA}   Rev. A", tam=1.8)

    c.texto(88, y + 6, "Proyecto", tam=1.6)
    c.texto(88, y + 12, maquina["titulo"], tam=3.4, negrita=True)
    c.texto(88, y + 18, f"Instalación {maquina['instalacion']}   Ubicación {maquina['ubicacion']}", tam=2.0)
    c.texto(88, y + 22.3, maquina["notas"], tam=1.7)

    c.texto(208, y + 6, "Título de la hoja", tam=1.6)
    c.texto(208, y + 14, titulo, tam=3.0, negrita=True)
    c.texto(208, y + 21, tipo, tam=2.0)

    c.texto(303, y + 6, "Norma", tam=1.6)
    c.texto(303, y + 12, "IEC 81346 / 60617" if tipo.startswith("Esquema el") else "ISO 1219-1", tam=2.0)
    c.texto(303, y + 18, "Formato A3", tam=2.0)

    c.texto(363, y + 6, "Hoja", tam=1.6)
    c.texto(385, y + 15, f"{hoja}", tam=6, negrita=True, ancla="c")
    c.texto(363, y + 22, f"de {total}", tam=2.0)
    if hoja < total:
        c.texto(408, y + 22, f"Sig. {hoja + 1}", tam=1.8, ancla="d")


# ---------------------------------------------------------------------------
# Símbolos eléctricos (vertical, de arriba abajo; ocupan 'alto' mm)
# ---------------------------------------------------------------------------

def ref_texto(c, x, y, nombre, extra=None, lado="d"):
    dx = 3.5 if lado == "d" else -3.5
    ancla = "i" if lado == "d" else "d"
    c.texto(x + dx, y, nombre, tam=2.2, negrita=True, ancla=ancla)
    if extra:
        c.texto(x + dx, y + 3, extra, tam=1.7, ancla=ancla)


def contacto_na(c, x, y, nombre=None, bornes=("13", "14"), extra=None, alto=12, lado="d"):
    """Contacto normalmente abierto entre y e y+alto."""
    c.linea(x, y, x, y + alto * 0.35)
    c.linea(x, y + alto * 0.65, x - 2.6, y + alto * 0.32, g=0.3)
    c.linea(x, y + alto * 0.65, x, y + alto)
    c.texto(x - 1.2, y + 2.2, bornes[0], tam=1.5, ancla="d")
    c.texto(x - 1.2, y + alto - 0.5, bornes[1], tam=1.5, ancla="d")
    if nombre:
        ref_texto(c, x, y + alto / 2, nombre, extra, lado)


def contacto_nc(c, x, y, nombre=None, bornes=("21", "22"), extra=None, alto=12, lado="d"):
    c.linea(x, y, x, y + alto * 0.35)
    c.linea(x, y + alto * 0.35, x + 2.2, y + alto * 0.35)
    c.linea(x, y + alto * 0.65, x + 2.8, y + alto * 0.28, g=0.3)
    c.linea(x, y + alto * 0.65, x, y + alto)
    c.texto(x - 1.2, y + 2.2, bornes[0], tam=1.5, ancla="d")
    c.texto(x - 1.2, y + alto - 0.5, bornes[1], tam=1.5, ancla="d")
    if nombre:
        ref_texto(c, x, y + alto / 2, nombre, extra, lado)


def pulsador(c, x, y, nombre, extra=None, nc=False, seta=False, bornes=None):
    if nc:
        contacto_nc(c, x, y, nombre, bornes or ("11", "12"), extra)
    else:
        contacto_na(c, x, y, nombre, bornes or ("13", "14"), extra)
    ym = y + 6
    c.linea(x - 1.3, ym, x - 6, ym, disc=True, g=0.2)
    if seta:
        c.polilinea([(x - 8, ym - 2.5), (x - 6.5, ym - 2.5), (x - 6.5, ym + 2.5), (x - 8, ym + 2.5)])
        c.linea(x - 8, ym - 2.5, x - 8, ym + 2.5, g=0.5)
    else:
        c.polilinea([(x - 6, ym - 2), (x - 7.5, ym - 2), (x - 7.5, ym + 2), (x - 6, ym + 2)])


def bobina(c, x, y, nombre, extra=None, espejo=None):
    """Bobina de contactor/relé: A1 arriba, A2 abajo. espejo = lista de (bornes, 'na'|'nc', ref)."""
    c.linea(x, y, x, y + 4)
    c.rect(x - 4, y + 4, 8, 5, g=0.35)
    c.linea(x, y + 9, x, y + 13)
    c.texto(x - 1.2, y + 3.2, "A1", tam=1.5, ancla="d")
    c.texto(x - 1.2, y + 12.6, "A2", tam=1.5, ancla="d")
    ref_texto(c, x + 1.5, y + 6.5, nombre, extra)
    if espejo:
        ye = y + 17
        c.linea(x - 7, ye - 2, x + 10, ye - 2, g=0.15)
        for i, (bornes, tipo, ref) in enumerate(espejo):
            yy = ye + i * 3.2
            simbolo = "NA" if tipo == "na" else "NC"
            c.texto(x - 7, yy, f"{bornes}", tam=1.5)
            c.texto(x - 0.5, yy, simbolo, tam=1.3)
            c.texto(x + 4, yy, ref, tam=1.5)


def interruptor_polos(c, xs, y, nombre, extra=None, alto=14, magneto=True, bornes=None):
    """Aparato de potencia de varios polos (interruptor, guardamotor, contactor)."""
    bornes = bornes or [("1", "2"), ("3", "4"), ("5", "6")]
    for x, (b1, b2) in zip(xs, bornes):
        c.linea(x, y, x, y + alto * 0.35)
        c.linea(x, y + alto * 0.65, x - 2.8, y + alto * 0.3, g=0.3)
        c.linea(x, y + alto * 0.65, x, y + alto)
        if magneto:
            c.linea(x - 0.9, y + alto * 0.35 - 0.9, x + 0.9, y + alto * 0.35 + 0.9)
            c.linea(x - 0.9, y + alto * 0.35 + 0.9, x + 0.9, y + alto * 0.35 - 0.9)
        c.texto(x - 1.0, y + 2.0, b1, tam=1.4, ancla="d")
        c.texto(x - 1.0, y + alto - 0.4, b2, tam=1.4, ancla="d")
    c.linea(xs[0] - 1.6, y + alto * 0.48, xs[-1] - 1.4, y + alto * 0.48, disc=True, g=0.18)
    ref_texto(c, xs[-1] + 1, y + alto / 2, nombre, extra)


def rele_termico(c, xs, y, nombre, extra=None):
    for x in xs:
        c.linea(x, y, x, y + 3)
        c.polilinea([(x, y + 3), (x + 1.5, y + 3), (x + 1.5, y + 6), (x, y + 6)], g=0.3)
        c.linea(x, y + 6, x, y + 10)
    c.rect(xs[0] - 2.5, y + 2, xs[-1] - xs[0] + 5.5, 5, g=0.2, disc=True)
    ref_texto(c, xs[-1] + 2.5, y + 5, nombre, extra)


def motor(c, x, y, nombre, extra=None):
    c.circulo(x, y + 7, 7, g=0.35)
    c.texto(x, y + 6.8, "M", tam=3.5, negrita=True, ancla="c")
    c.texto(x, y + 10.4, "3~", tam=2.0, ancla="c")
    ref_texto(c, x + 5, y + 4, nombre, extra)
    for i, b in enumerate(("U1", "V1", "W1")):
        c.texto(x - 6 + i * 5.2, y - 0.6, b, tam=1.4, ancla="c")


def borne(c, x, y, nombre):
    c.circulo(x, y, 0.9, g=0.2)
    c.texto(x + 1.6, y + 0.7, nombre, tam=1.6)


def fusible(c, x, y, nombre, extra=None):
    c.linea(x, y, x, y + 3)
    c.rect(x - 1.2, y + 3, 2.4, 7, g=0.3)
    c.linea(x, y + 3, x, y + 10, g=0.15)
    c.linea(x, y + 10, x, y + 13)
    if nombre:
        ref_texto(c, x + 1, y + 7, nombre, extra)


def lampara(c, x, y, nombre, extra=None):
    c.linea(x, y, x, y + 3)
    c.circulo(x, y + 6.5, 3.5, g=0.3)
    d = 3.5 * 0.707
    c.linea(x - d, y + 6.5 - d, x + d, y + 6.5 + d)
    c.linea(x - d, y + 6.5 + d, x + d, y + 6.5 - d)
    c.linea(x, y + 10, x, y + 13)
    c.texto(x - 1.2, y + 2.4, "X1", tam=1.4, ancla="d")
    c.texto(x - 1.2, y + 12.6, "X2", tam=1.4, ancla="d")
    ref_texto(c, x + 2, y + 6.5, nombre, extra)


def bobina_valvula(c, x, y, nombre, extra=None):
    c.linea(x, y, x, y + 4)
    c.rect(x - 4, y + 4, 8, 5, g=0.35)
    c.linea(x - 4, y + 9, x + 4, y + 4, g=0.2)
    c.linea(x, y + 9, x, y + 13)
    ref_texto(c, x + 1.5, y + 6.5, nombre, extra)


def presostato(c, x, y, nombre, extra=None):
    contacto_na(c, x, y, nombre, ("1", "4"), extra)
    ym = y + 6
    c.linea(x - 1.3, ym, x - 5, ym, disc=True, g=0.2)
    c.polilinea([(x - 5, ym - 2.5), (x - 9.5, ym - 2.5), (x - 9.5, ym + 2.5), (x - 5, ym + 2.5)], cerrar=True)
    c.texto(x - 7.2, ym + 1, "P", tam=2.2, negrita=True, ancla="c")


def final_carrera(c, x, y, nombre, extra=None):
    contacto_na(c, x, y, nombre, ("13", "14"), extra)
    ym = y + 6
    c.linea(x - 1.3, ym, x - 5, ym, disc=True, g=0.2)
    c.polilinea([(x - 5, ym - 2.5), (x - 8, ym), (x - 5, ym + 2.5)])


def hilo(c, x1, y1, x2, y2, g=0.3):
    c.linea(x1, y1, x2, y2, g=g)


def destino(c, x, y, texto, izquierda=False):
    """Flecha de continuación con referencia cruzada (p. ej. '24V /4.1')."""
    if izquierda:
        c.polilinea([(x, y), (x - 2.5, y - 1.3), (x - 2.5, y + 1.3)], cerrar=True)
        c.texto(x - 3.5, y + 0.8, texto, tam=1.8, ancla="d")
    else:
        c.polilinea([(x, y - 1.3), (x + 2.5, y), (x, y + 1.3)], cerrar=True)
        c.texto(x + 3.5, y + 0.8, texto, tam=1.8)


def bus(c, y, x1, x2, nombre, origen=None, final=None):
    c.linea(x1, y, x2, y, g=0.35)
    c.texto(x1 - 1.5, y + 0.8, nombre, tam=2.0, negrita=True, ancla="d")
    if origen:
        c.texto(x1 + 1, y - 1.2, origen, tam=1.6)
    if final:
        destino(c, x2, y, final)


def tabla(c, x, y, columnas, filas, alto=5.2, tam=1.9, cabecera=True):
    """columnas = [(titulo, ancho)]."""
    ancho = sum(a for _, a in columnas)
    n = len(filas) + (1 if cabecera else 0)
    c.rect(x, y, ancho, n * alto, g=0.35)
    for i in range(1, n):
        c.linea(x, y + i * alto, x + ancho, y + i * alto, g=0.15 if i > 1 else 0.35)
    xx = x
    for _, a in columnas[:-1]:
        xx += a
        c.linea(xx, y, xx, y + n * alto, g=0.15)
    fila0 = 0
    if cabecera:
        xx = x
        for titulo, a in columnas:
            c.texto(xx + 1.5, y + alto - 1.5, titulo, tam=tam, negrita=True)
            xx += a
        fila0 = 1
    for i, fila in enumerate(filas):
        xx = x
        for (_, a), valor in zip(columnas, fila):
            c.texto(xx + 1.5, y + (i + fila0 + 1) * alto - 1.5, str(valor), tam=tam)
            xx += a


# ---------------------------------------------------------------------------
# Símbolos hidráulicos
# ---------------------------------------------------------------------------

def bomba(c, x, y, nombre, extra=None):
    c.circulo(x, y, 7, g=0.35)
    c.polilinea([(x, y - 7), (x - 2.5, y - 3), (x + 2.5, y - 3)], cerrar=True, relleno=True)
    if nombre:
        ref_texto(c, x + 6, y - 2, nombre, extra)


def motor_h(c, x, y, nombre=None, extra=None):
    c.circulo(x, y, 6, g=0.35)
    c.texto(x, y + 1.3, "M", tam=3.5, negrita=True, ancla="c")
    if nombre:
        ref_texto(c, x + 5, y, nombre, extra)


def deposito(c, x, y, w=60, h=16, nombre=None, extra=None):
    c.polilinea([(x, y), (x, y + h), (x + w, y + h), (x + w, y)], g=0.5)
    if nombre:
        c.texto(x + w / 2, y + h - 4, nombre, tam=2.2, negrita=True, ancla="c")
        if extra:
            c.texto(x + w / 2, y + h - 1.2, extra, tam=1.7, ancla="c")


def retorno_tanque(c, x, y):
    c.polilinea([(x - 3, y), (x - 3, y + 2.5), (x + 3, y + 2.5), (x + 3, y)], g=0.35)


def filtro(c, x, y, nombre, extra=None, vertical=False):
    c.polilinea([(x, y - 5), (x + 5, y), (x, y + 5), (x - 5, y)], cerrar=True, g=0.35)
    if vertical:
        c.linea(x - 5, y, x + 5, y, disc=True, g=0.2)
        ref_texto(c, x + 4, y - 2, nombre, extra)
    else:
        c.linea(x, y - 5, x, y + 5, disc=True, g=0.2)
        ref_texto(c, x + 3, y - 8, nombre, extra)


def antirretorno(c, x, y, nombre=None, extra=None):
    c.circulo(x, y, 1.8, g=0.3)
    c.polilinea([(x - 2.8, y + 3), (x, y + 1.8), (x + 2.8, y + 3)])
    if nombre:
        ref_texto(c, x + 2, y, nombre, extra)


def limitadora(c, x, y, nombre, extra=None):
    """Válvula limitadora de presión (cuadrado con flecha y muelle)."""
    c.rect(x - 6, y - 6, 12, 12, g=0.35)
    c.flecha(x - 2, y + 6, x - 2, y - 4)
    c.linea(x - 2, y - 6, x - 2, y - 6)
    c.zigzag(x + 6, y, x + 13, y)
    c.linea(x - 6, y, x - 10, y, disc=True, g=0.2)
    c.linea(x - 10, y, x - 10, y - 4, disc=True, g=0.2)
    ref_texto(c, x + 10, y - 6, nombre, extra)


def manometro(c, x, y, nombre, extra=None):
    c.circulo(x, y, 4.5, g=0.3)
    c.flecha(x - 2.5, y + 2.5, x + 2.5, y - 2.5, g=0.2, punta=1.4)
    ref_texto(c, x + 3, y, nombre, extra)


def presostato_h(c, x, y, nombre, extra=None):
    c.rect(x - 5, y - 5, 10, 10, g=0.35)
    c.zigzag(x + 5, y, x + 10, y, n=3, amp=1)
    c.texto(x, y + 1, "P", tam=2.4, negrita=True, ancla="c")
    c.linea(x - 5, y + 2.5, x - 8, y + 2.5, g=0.2)
    ref_texto(c, x + 9, y - 5, nombre, extra)


def estranguladora(c, x, y, nombre, extra=None):
    c.rect(x - 6, y - 7, 12, 14, g=0.3, disc=True)
    c.polilinea([(x - 1.5, y - 5), (x - 0.4, y), (x - 1.5, y + 5)], g=0.3)
    c.polilinea([(x + 1.5, y - 5), (x + 0.4, y), (x + 1.5, y + 5)], g=0.3)
    c.flecha(x - 4, y + 4, x + 4, y - 4, g=0.2, punta=1.4)
    ref_texto(c, x + 5, y - 6, nombre, extra)


def valvula_43(c, x, y, sol_izq, sol_der, ref_izq, ref_der, nombre):
    """Distribuidor 4/3 centro cerrado, mando por electroimanes. x,y = esquina sup. izq."""
    l = 14
    for i in range(3):
        c.rect(x + i * l, y, l, l, g=0.35)
    # caja izquierda: P->A, B->T paralelas
    c.flecha(x + 4, y + l, x + 4, y + 1.5, g=0.25)
    c.flecha(x + 10, y + 1.5, x + 10, y + l - 0.5, g=0.25)
    # centro: todo cerrado
    for xx in (x + l + 4, x + l + 10):
        c.linea(xx, y + l, xx, y + l - 3.5)
        c.linea(xx - 1.5, y + l - 3.5, xx + 1.5, y + l - 3.5)
        c.linea(xx, y, xx, y + 3.5)
        c.linea(xx - 1.5, y + 3.5, xx + 1.5, y + 3.5)
    # caja derecha: cruzadas
    c.flecha(x + 2 * l + 4, y + l, x + 2 * l + 10, y + 1.5, g=0.25)
    c.flecha(x + 2 * l + 4, y + 1.5, x + 2 * l + 10, y + l - 1.5, g=0.25)
    # electroimanes y muelles
    for lado, sol, ref in ((-1, sol_izq, ref_izq), (1, sol_der, ref_der)):
        bx = x - 8 if lado < 0 else x + 3 * l
        c.rect(bx, y + 3, 8, 8, g=0.3)
        c.linea(bx + 1, y + 10, bx + 7, y + 4, g=0.2)
        c.zigzag(bx + (8 if lado < 0 else 0), y + 1, bx + (14 if lado < 0 else -6), y + 1, n=3, amp=0.8)
        tx = bx + 4
        c.texto(tx, y - 5, sol, tam=2.2, negrita=True, ancla="c")
        c.texto(tx, y - 2, ref, tam=1.7, ancla="c")
    c.texto(x + 1.5 * l, y + l + 9, nombre, tam=2.2, negrita=True, ancla="c")
    for i, letra in enumerate(("A", "B")):
        c.texto(x + l + 4 + i * 6, y - 1, letra, tam=1.6, ancla="c")
    for i, letra in enumerate(("P", "T")):
        c.texto(x + l + 4 + i * 6, y + l + 3.2, letra, tam=1.6, ancla="c")
    return [(x + l + 4, y), (x + l + 10, y), (x + l + 4, y + l), (x + l + 10, y + l)]  # A, B, P, T


def valvula_22(c, x, y, sol, ref, nombre, extra=None):
    """Válvula 2/2 de asiento, normalmente cerrada, con electroimán."""
    l = 12
    c.rect(x, y, l, l, g=0.35)
    c.rect(x + l, y, l, l, g=0.35)
    c.flecha(x + 6, y + l, x + 6, y + 1.5)
    xx = x + l + 6
    c.linea(xx, y + l, xx, y + l - 3.5)
    c.linea(xx - 1.5, y + l - 3.5, xx + 1.5, y + l - 3.5)
    c.linea(xx, y, xx, y + 3.5)
    c.linea(xx - 1.5, y + 3.5, xx + 1.5, y + 3.5)
    c.rect(x - 8, y + 2, 8, 8, g=0.3)
    c.linea(x - 7, y + 9, x - 1, y + 3, g=0.2)
    c.zigzag(x + 2 * l, y + 6, x + 2 * l + 6, y + 6, n=3, amp=0.8)
    c.texto(x - 4, y - 4.5, sol, tam=2.2, negrita=True, ancla="c")
    c.texto(x - 4, y - 1.5, ref, tam=1.7, ancla="c")
    ref_texto(c, x + 2 * l + 4, y + l + 4, nombre, extra)
    return (x + l + 6, y), (x + l + 6, y + l)


def cilindro(c, x, y, nombre, extra=None, largo=70, alto=16):
    c.rect(x, y, largo, alto, g=0.45)
    px = x + largo * 0.35
    c.linea(px, y, px, y + alto, g=1.0)
    c.rect(px, y + alto / 2 - 1.5, largo * 0.65 + 25, 3, g=0.35)
    c.texto(x + largo / 2, y - 6, nombre, tam=2.4, negrita=True, ancla="c")
    if extra:
        c.texto(x + largo / 2, y - 3, extra, tam=1.7, ancla="c")
    return (x + 6, y + alto), (x + largo - 6, y + alto)  # cámara superior (A) e inferior (B)


def tuberia(c, puntos, disc=False):
    c.polilinea(puntos, g=0.45 if not disc else 0.25, disc=disc)


# ---------------------------------------------------------------------------
# Escritura de PDF (Helvetica y Helvetica-Bold, flujos comprimidos)
# ---------------------------------------------------------------------------

def escribir_pdf(ruta: Path, hojas: list[Lienzo], titulo: str):
    w, h = _n(ANCHO * MM), _n(ALTO * MM)
    objetos: list[bytes] = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"",  # páginas, se rellena después
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>",
        b"<< /Title (" + _esc(titulo) + b") /Producer (archivman ejemplos/generar.py) >>",
    ]
    hijos = []
    for lienzo in hojas:
        datos = zlib.compress(lienzo.contenido(), 9)
        num_pag = len(objetos) + 1
        hijos.append(f"{num_pag} 0 R".encode())
        objetos.append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] "
            f"/Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> "
            f"/Contents {num_pag + 1} 0 R >>".encode()
        )
        objetos.append(
            f"<< /Length {len(datos)} /Filter /FlateDecode >>\nstream\n".encode()
            + datos + b"\nendstream"
        )
    objetos[1] = b"<< /Type /Pages /Kids [" + b" ".join(hijos) + f"] /Count {len(hojas)} >>".encode()

    salida = bytearray(b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n")
    posiciones = []
    for i, obj in enumerate(objetos, start=1):
        posiciones.append(len(salida))
        salida += f"{i} 0 obj\n".encode() + obj + b"\nendobj\n"
    xref = len(salida)
    salida += f"xref\n0 {len(objetos) + 1}\n0000000000 65535 f \n".encode()
    for p in posiciones:
        salida += f"{p:010d} 00000 n \n".encode()
    salida += (f"trailer\n<< /Size {len(objetos) + 1} /Root 1 0 R /Info 5 0 R >>\n"
               f"startxref\n{xref}\n%%EOF\n").encode()
    ruta.parent.mkdir(parents=True, exist_ok=True)
    ruta.write_bytes(bytes(salida))


# ---------------------------------------------------------------------------
# Máquina de ejemplo: PRENSA 15 (inventada)
# ---------------------------------------------------------------------------

PRENSA = {
    "carpeta": "prensa-15",
    "titulo": "PRENSA HIDRÁULICA 15",
    "instalacion": "=A1",
    "ubicacion": "+P2",
    "notas": "Prensa de 150 t, mando por autómata. Máquina inventada.",
}
TIPO_E = "Esquema eléctrico"
TIPO_H = "Esquema hidráulico"

HOJAS_E = [
    "Portada e índice",
    "Alimentación y potencia",
    "Alimentación de mando 24 V DC",
    "Mando de contactores",
    "Entradas del autómata",
    "Salidas del autómata",
    "Regleteros -X1 y -X2",
]
HOJAS_H = [
    "Grupo hidráulico",
    "Mando del cilindro principal",
    "Lista de componentes",
]


def hoja_portada(m, tipo, hojas, otras):
    c = Lienzo()
    marco(c, m, tipo, 1, len(hojas), hojas[0])
    c.texto(210, 55, m["titulo"], tam=11, negrita=True, ancla="c")
    c.texto(210, 72, tipo.upper(), tam=7, ancla="c")
    c.texto(210, 84, AVISO, tam=3.5, negrita=True, ancla="c")
    c.texto(210, 92, f"Instalación {m['instalacion']}  ·  Ubicación {m['ubicacion']}", tam=3, ancla="c")
    tabla(c, 120, 110, [("Hoja", 20), ("Título", 110), ("Rev.", 20), ("Fecha", 30)],
          [(i + 1, t, "A", FECHA) for i, t in enumerate(hojas)], alto=6.5, tam=2.4)
    c.texto(120, 110 + 6.5 * (len(hojas) + 1) + 10, "Documentación relacionada:", tam=2.4, negrita=True)
    for i, o in enumerate(otras):
        c.texto(124, 110 + 6.5 * (len(hojas) + 1) + 16 + i * 5, o, tam=2.2)
    c.texto(120, 230, "Referencias cruzadas: /hoja.columna  (p. ej. /4.2 = hoja 4, columna 2)", tam=2.2)
    c.texto(120, 236, "Prefijos: = instalación, + ubicación, - aparato; bornes como X1:15", tam=2.2)
    return c


def hoja_potencia(m):
    c = Lienzo()
    marco(c, m, TIPO_E, 2, len(HOJAS_E), HOJAS_E[1])
    yL = [30, 35, 40]
    yPE = 46
    # Acometida e interruptor general
    c.texto(20, 18, "Acometida 400 V 3~ 50 Hz", tam=2.2, negrita=True)
    xs = [22, 27, 32]
    for x in xs:
        hilo(c, x, 21, x, 52)
    interruptor_polos(c, xs, 52, "-Q1", "Interruptor general 63 A", alto=16, magneto=False)
    # Barras (las etiquetas quedan a la izquierda de x=70)
    for nombre, y in zip(("L1", "L2", "L3"), yL):
        bus(c, y, 70, 395, nombre)
    bus(c, yPE, 70, 395, "PE")
    # Salidas de -Q1 hacia las barras, sin cruces
    for i, (x, y) in enumerate(zip(xs, yL)):
        yb = 72 + 4 * i
        xv = 50 + 4 * i
        hilo(c, x, 68, x, yb)
        hilo(c, x, yb, xv, yb)
        hilo(c, xv, yb, xv, y)
        hilo(c, xv, y, 70, y)
        c.punto(70, y)
    hilo(c, 40, 21, 40, yPE)
    hilo(c, 40, yPE, 70, yPE)
    c.punto(70, yPE)

    # Columna 2-3: bomba hidráulica -M1
    def salida_motor(cx, q, q_extra, km, km_ref, f, f_extra, mot, mot_extra, bornes_x):
        xs = [cx - 5, cx, cx + 5]
        for x, y in zip(xs, yL):
            c.punto(x, y)
            hilo(c, x, y, x, 60)
        interruptor_polos(c, xs, 60, q, q_extra, alto=14)
        for x in xs:
            hilo(c, x, 74, x, 84)
        interruptor_polos(c, xs, 84, km, km_ref, alto=14, magneto=False)
        for x in xs:
            hilo(c, x, 98, x, 106)
        rele_termico(c, xs, 106, f, f_extra)
        for i, (x, b) in enumerate(zip(xs, bornes_x)):
            yb = 124 + 4 * i  # escalonados para que no se pisen las etiquetas
            hilo(c, x, 116, x, yb)
            borne(c, x, yb, b)
            hilo(c, x, yb + 1, x, 150)
        motor(c, cx, 150, mot, mot_extra)
        c.punto(cx + 9, yPE)
        hilo(c, cx + 9, yPE, cx + 9, 157)
        hilo(c, cx + 9, 157, cx + 7, 157)
        c.texto(cx + 10, 160, "PE", tam=1.5)

    salida_motor(col_x(2.5), "-Q2", "Guardamotor 14-20 A", "-KM1", "/4.2", "-F2", "Térmico 16 A  /5.6",
                 "-M1", "Bomba hidráulica 7,5 kW  /H1.2", ["X1:1", "X1:2", "X1:3"])
    salida_motor(col_x(4.5), "-Q3", "Guardamotor 1-1,6 A", "-KM3", "/4.4", "-F3", "Térmico 1,2 A",
                 "-M2", "Ventilador del aceite 0,37 kW", ["X1:4", "X1:5", "X1:6"])
    salida_motor(col_x(6.2), "-Q4", "Guardamotor 2,5-4 A", "-KM30", "/4.6", "-F4", "Térmico 3,2 A",
                 "-M3", "Bomba de llenado 1,1 kW", ["X1:7", "X1:8", "X1:9"])
    # Transformador de mando
    cx = col_x(7.7)
    for x, y in zip((cx - 3, cx + 3), yL[:2]):
        c.punto(x, y)
        hilo(c, x, y, x, 60)
    for x in (cx - 3, cx + 3):
        fusible(c, x, 60, None)
    c.texto(cx + 5, 67, "-F1", tam=2.2, negrita=True)
    c.texto(cx + 5, 70, "2 x 2 A gG", tam=1.7)
    hilo(c, cx - 3, 73, cx - 3, 82)
    hilo(c, cx + 3, 73, cx + 3, 82)
    hilo(c, cx - 3, 82, cx + 3, 82)
    hilo(c, cx, 82, cx, 86)
    c.circulo(cx, 91, 5, g=0.35)
    c.circulo(cx, 98, 5, g=0.35)
    c.texto(cx + 7, 93, "-T1", tam=2.2, negrita=True)
    c.texto(cx + 7, 96, "400/230 V 250 VA", tam=1.7)
    hilo(c, cx, 103, cx, 112)
    destino(c, cx, 112 + 0.0, "230 V  /3.1")
    return c


def hoja_mando_24v(m):
    c = Lienzo()
    marco(c, m, TIPO_E, 3, len(HOJAS_E), HOJAS_E[2])
    c.texto(col_x(1) - 15, 25, "230 V desde -T1  /2.8", tam=2.0)
    x = col_x(1)
    hilo(c, x, 30, x, 40)
    fusible(c, x, 40, "-F5", "4 A")
    hilo(c, x, 53, x, 62)
    c.rect(x - 12, 62, 40, 22, g=0.4)
    c.texto(x + 8, 70, "-G1", tam=2.4, negrita=True, ancla="c")
    c.texto(x + 8, 75, "Fuente 230 V AC / 24 V DC 5 A", tam=1.6, ancla="c")
    c.texto(x + 8, 80, "~  /  =", tam=2.2, ancla="c")
    for i, (b, y) in enumerate((("L+", 60), ("M", 70))):
        pass
    xp, xm = x + 22, x + 26
    hilo(c, xp, 84, xp, 95)
    hilo(c, xm, 84, xm, 103)
    c.texto(xp - 1.5, 87, "L+", tam=1.5, ancla="d")
    c.texto(xm + 1.5, 87, "M", tam=1.5)
    fusible(c, xp, 95, "-F10", "2 A  24 V DC")
    hilo(c, xp, 108, xp, 110)
    hilo(c, xp, 110, 395, 110)
    hilo(c, xm, 103, xm, 230)
    hilo(c, xm, 230, 395, 230)
    destino(c, 395, 110, "24V  /4.1")
    destino(c, 395, 230, "0V  /4.1")
    c.texto(200, 108, "24V", tam=2.2, negrita=True)
    c.texto(200, 228, "0V", tam=2.2, negrita=True)
    # Cadena de emergencia y relé de seguridad
    xs = col_x(3)
    c.punto(xs, 110)
    hilo(c, xs, 110, xs, 125)
    pulsador(c, xs, 125, "-S1", "Seta de emergencia  /5.7", nc=True, seta=True, bornes=("11", "12"))
    hilo(c, xs, 137, xs, 145)
    borne(c, xs, 145, "X1:10")
    hilo(c, xs, 146, xs, 155)
    c.rect(xs - 6, 155, 70, 34, g=0.4)
    c.texto(xs + 29, 162, "-K15", tam=2.6, negrita=True, ancla="c")
    c.texto(xs + 29, 167, "Relé de seguridad, categoría 3", tam=1.7, ancla="c")
    for i, b in enumerate(("S11", "S12", "S21", "S22", "13", "14", "23", "24")):
        c.texto(xs - 3 + i * 8.5, 158.5 if i < 4 else 186.5, b, tam=1.5)
    c.texto(xs + 4, 176, "Rearme: -S4  /5.7", tam=1.7)
    c.texto(xs + 4, 180, "Salida 13-14: 24V-S  /4.1", tam=1.7)
    hilo(c, xs + 30, 189, xs + 30, 200)
    destino(c, xs + 30, 200, "24V-S  /4.1")
    hilo(c, xs + 60, 189, xs + 60, 230)
    c.punto(xs + 60, 230)
    # Toma de servicio y alumbrado del armario
    xt = col_x(6)
    c.texto(xt - 10, 125, "Alumbrado del armario", tam=2.0, negrita=True)
    c.punto(xt, 110)
    hilo(c, xt, 110, xt, 135)
    contacto_na(c, xt, 135, "-S9", ("13", "14"), "Puerta abierta")
    hilo(c, xt, 147, xt, 160)
    lampara(c, xt, 160, "-E1", "LED 24 V 6 W")
    hilo(c, xt, 173, xt, 230)
    c.punto(xt, 230)
    return c


def hoja_contactores(m):
    c = Lienzo()
    marco(c, m, TIPO_E, 4, len(HOJAS_E), HOJAS_E[3])
    y24, y0 = 30, 225
    bus(c, y24, 25, 395, "24V-S", "/3.3")
    bus(c, y0, 25, 395, "0V", "/3.1")

    # Columna 1-2: marcha/paro bomba -KM1 con autorretención
    x = col_x(1.5)
    c.punto(x, y24)
    hilo(c, x, y24, x, 40)
    borne(c, x, 44, "X1:11")
    hilo(c, x, 45, x, 52)
    pulsador(c, x, 52, "-S3", "Paro bomba  /5.2", nc=True, bornes=("11", "12"))
    hilo(c, x, 64, x, 76)
    c.punto(x, 76)
    pulsador(c, x, 76, "-S2", "Marcha bomba  /5.1")
    hilo(c, x, 88, x, 100)
    c.punto(x, 100)
    xr = x + 32
    hilo(c, x, 76, xr, 76)
    contacto_na(c, xr, 76, "-KM1", ("13", "14"), "/4.2")
    hilo(c, xr, 88, xr, 100)
    hilo(c, xr, 100, x, 100)
    hilo(c, x, 100, x, 112)
    contacto_nc(c, x, 112, "-F2", ("95", "96"), "/2.3")
    hilo(c, x, 124, x, 140)
    borne(c, x, 140, "X1:12")
    hilo(c, x, 141, x, 150)
    bobina(c, x, 150, "-KM1", "Bomba hidráulica", espejo=[
        ("1-2", "na", "/2.2"), ("3-4", "na", "/2.3"), ("5-6", "na", "/2.3"),
        ("13-14", "na", "/4.2"), ("23-24", "na", "/4.8"), ("31-32", "nc", "/4.6"),
    ])
    hilo(c, x, 163, x, y0)
    c.punto(x, y0)

    # Columna 4: ventilador -KM3, mandado por relé -KA1 del autómata
    x = col_x(4)
    c.punto(x, y24)
    hilo(c, x, y24, x, 60)
    contacto_na(c, x, 60, "-KA1", ("11", "14"), "/4.3")
    hilo(c, x, 72, x, 100)
    borne(c, x, 100, "X1:15")
    hilo(c, x, 101, x, 150)
    bobina(c, x, 150, "-KM3", "Ventilador del aceite", espejo=[
        ("1-2", "na", "/2.4"), ("3-4", "na", "/2.5"), ("5-6", "na", "/2.5"), ("13-14", "na", "/5.8"),
    ])
    hilo(c, x, 163, x, y0)
    c.punto(x, y0)
    c.texto(x + 8, 145, "Bobina -KM3:A1 desde X1:15", tam=1.6)

    # Columna 3: relé -KA1 desde salida %Q1.0
    x = col_x(3)
    c.texto(x - 12, 128, "desde -A11 %Q1.0  /6.1", tam=1.7)
    hilo(c, x, 132, x, 150)
    bobina(c, x, 150, "-KA1", "Relé ventilador", espejo=[("11-14", "na", "/4.4")])
    hilo(c, x, 163, x, y0)
    c.punto(x, y0)

    # Columna 6: bomba de llenado -KM30, por presostato -B4 y enclavada con -KM1
    x = col_x(6)
    c.punto(x, y24)
    hilo(c, x, y24, x, 50)
    presostato(c, x, 50, "-B4", "Presostato 150 bar  /H2.6")
    hilo(c, x, 62, x, 80)
    contacto_nc(c, x, 80, "-KM1", ("31", "32"), "/4.2")
    hilo(c, x, 92, x, 120)
    borne(c, x, 120, "X1:16")
    hilo(c, x, 121, x, 150)
    bobina(c, x, 150, "-KM30", "Bomba de llenado", espejo=[
        ("1-2", "na", "/2.6"), ("3-4", "na", "/2.6"), ("5-6", "na", "/2.7"),
    ])
    hilo(c, x, 163, x, y0)
    c.punto(x, y0)

    # Columna 8: lámpara bomba en marcha
    x = col_x(7.8)
    c.punto(x, y24)
    hilo(c, x, y24, x, 70)
    contacto_na(c, x, 70, "-KM1", ("23", "24"), "/4.2")
    hilo(c, x, 82, x, 150)
    lampara(c, x, 150, "-H1", "Bomba en marcha (verde)")
    hilo(c, x, 163, x, y0)
    c.punto(x, y0)
    return c


ENTRADAS = [
    ("%I0.0", "-S2", "Marcha bomba", "pulsador", "/4.1", "X2:1"),
    ("%I0.1", "-S3", "Paro bomba", "pulsador_nc", "/4.1", "X2:2"),
    ("%I0.2", "-B1", "Cilindro arriba", "final", "/H2.4", "X2:3"),
    ("%I0.3", "-B2", "Cilindro abajo", "final", "/H2.4", "X2:4"),
    ("%I0.4", "-B4", "Presión alcanzada 150 bar", "presostato", "/H2.6", "X2:5"),
    ("%I0.5", "-F2", "Térmico bomba", "nc", "/2.3", "X2:6"),
    ("%I0.6", "-K15", "Seguridad correcta 23-24", "na", "/3.3", "X2:7"),
    ("%I0.7", "-S4", "Rearme seguridad", "pulsador", "/3.3", "X2:8"),
]

SALIDAS = [
    ("%Q1.0", "-KA1", "Ventilador del aceite", "bobina", "/4.3", "X2:11"),
    ("%Q1.1", "=A1+P2-Y12", "Bajada del cilindro", "valvula", "/H2.3", "X2:12"),
    ("%Q1.2", "=A1+P2-Y13", "Subida del cilindro", "valvula", "/H2.3", "X2:13"),
    ("%Q1.3", "=A1+P2-Y14", "Bajada rápida", "valvula", "/H2.5", "X2:14"),
    ("%Q1.4", "-H2", "Avería (rojo)", "lampara", "", "X2:15"),
    ("%Q1.5", "-H3", "Ciclo en curso (blanco)", "lampara", "", "X2:16"),
]


def hoja_entradas(m):
    c = Lienzo()
    marco(c, m, TIPO_E, 5, len(HOJAS_E), HOJAS_E[4])
    y24 = 30
    bus(c, y24, 25, 395, "24V", "/3.1")
    for i, (dir_, ref, desc, tipo, cruz, b) in enumerate(ENTRADAS):
        x = col_x(i + 1)
        c.punto(x, y24)
        hilo(c, x, y24, x, 60)
        if tipo == "pulsador":
            pulsador(c, x, 60, ref, cruz)
        elif tipo == "pulsador_nc":
            pulsador(c, x, 60, ref, cruz, nc=True, bornes=("21", "22"))
        elif tipo == "final":
            final_carrera(c, x, 60, ref, cruz)
        elif tipo == "presostato":
            presostato(c, x, 60, ref, cruz)
        elif tipo == "nc":
            contacto_nc(c, x, 60, ref, ("97", "98") if ref == "-F2" else ("21", "22"), cruz)
        else:
            contacto_na(c, x, 60, ref, ("23", "24"), cruz)
        c.texto(x - 18, 90, desc, tam=1.7)
        hilo(c, x, 72, x, 110)
        borne(c, x, 110, b)
        hilo(c, x, 111, x, 160)
        c.texto(x + 1.5, 158, dir_, tam=2.2, negrita=True)
    c.rect(col_x(1) - 15, 160, col_x(8) - col_x(1) + 30, 30, g=0.45)
    c.texto(col_x(4.5), 172, "-A10   Autómata, módulo de entradas digitales DI 8 x 24 V DC", tam=2.6, negrita=True, ancla="c")
    c.texto(col_x(4.5), 178, "Dirección inicial %I0.0 · tarjeta 1 · bastidor 0", tam=1.9, ancla="c")
    for i in range(8):
        c.texto(col_x(i + 1), 165, f"{i}", tam=1.6, ancla="c")
    c.texto(col_x(1) - 13, 187, "1M", tam=1.6)
    hilo(c, col_x(1) - 10, 190, col_x(1) - 10, 205)
    destino(c, col_x(1) - 10, 205, "0V  /3.2")
    return c


def hoja_salidas(m):
    c = Lienzo()
    marco(c, m, TIPO_E, 6, len(HOJAS_E), HOJAS_E[5])
    c.rect(col_x(1) - 15, 28, col_x(6) - col_x(1) + 30, 30, g=0.45)
    c.texto(col_x(3.5), 40, "-A11   Autómata, módulo de salidas digitales DO 8 x 24 V DC 0,5 A", tam=2.6, negrita=True, ancla="c")
    c.texto(col_x(3.5), 46, "Dirección inicial %Q1.0 · tarjeta 2 · bastidor 0", tam=1.9, ancla="c")
    c.texto(col_x(1) - 13, 32, "2L+  desde 24V-S  /3.3", tam=1.6)
    y0 = 225
    bus(c, y0, 25, 395, "0V", "/3.1")
    for i, (dir_, ref, desc, tipo, cruz, b) in enumerate(SALIDAS):
        x = col_x(i + 1)
        c.texto(x + 1.5, 55, dir_, tam=2.2, negrita=True)
        hilo(c, x, 58, x, 95)
        borne(c, x, 95, b)
        hilo(c, x, 96, x, 140)
        if tipo == "bobina":
            bobina(c, x, 140, ref, desc + "  " + cruz)
        elif tipo == "valvula":
            bobina_valvula(c, x, 140, ref, desc)
            c.texto(x + 5, 152, f"hidráulico {cruz}", tam=1.7)
        else:
            lampara(c, x, 140, ref, desc)
        hilo(c, x, 153, x, y0)
        c.punto(x, y0)
        if tipo == "valvula":
            c.texto(x - 4.5, 190, "Conector DIN 43650 con LED", tam=1.5, rot=90)
    x = col_x(7.5)
    c.texto(x - 20, 60, "Reserva %Q1.6 / %Q1.7", tam=1.8)
    c.texto(x - 20, 66, "Diodos de libre circulación en", tam=1.6)
    c.texto(x - 20, 69.5, "todas las bobinas de válvula", tam=1.6)
    return c


def hoja_regleteros(m):
    c = Lienzo()
    marco(c, m, TIPO_E, 7, len(HOJAS_E), HOJAS_E[6])
    x1 = [
        ("X1:1", "-F2:2", "-M1:U1", "/2.2"), ("X1:2", "-F2:4", "-M1:V1", "/2.3"), ("X1:3", "-F2:6", "-M1:W1", "/2.3"),
        ("X1:4", "-F3:2", "-M2:U1", "/2.4"), ("X1:5", "-F3:4", "-M2:V1", "/2.5"), ("X1:6", "-F3:6", "-M2:W1", "/2.5"),
        ("X1:7", "-F4:2", "-M3:U1", "/2.6"), ("X1:8", "-F4:4", "-M3:V1", "/2.6"), ("X1:9", "-F4:6", "-M3:W1", "/2.7"),
        ("X1:10", "-K15:S11", "-S1:11", "/3.3"), ("X1:11", "24V-S", "-S3:11", "/4.1"), ("X1:12", "-F2:96", "-KM1:A1", "/4.1"),
        ("X1:13", "reserva", "", ""), ("X1:14", "reserva", "", ""), ("X1:15", "-KA1:14", "-KM3:A1", "/4.4"),
        ("X1:16", "-KM1:32", "-KM30:A1", "/4.6"),
    ]
    x2 = [(d[5], d[0], d[1], d[4]) for d in ENTRADAS] + [(d[5], d[0], d[1], d[4]) for d in SALIDAS]
    c.texto(25, 25, "Regletero -X1  (potencia y mando, armario +P2)", tam=2.6, negrita=True)
    tabla(c, 25, 30, [("Borne", 22), ("Interior", 34), ("Exterior", 34), ("Hoja", 18)], x1, alto=5.6)
    c.texto(225, 25, "Regletero -X2  (autómata, armario +P2)", tam=2.6, negrita=True)
    tabla(c, 225, 30, [("Borne", 22), ("Autómata", 26), ("Aparato", 44), ("Hoja", 18)], x2, alto=5.6)
    c.texto(25, 140, "Notas:", tam=2.2, negrita=True)
    notas = [
        "1. Sección de mando 0,75 mm2 azul oscuro (24 V DC); potencia 2,5 mm2 negro.",
        "2. Los bornes X1:13 y X1:14 quedan de reserva.",
        "3. Apretar bornes de potencia a 0,8 Nm. Revisar tras las primeras 100 horas.",
        "4. Averías conocidas: si no baja el cilindro, comprobar -Y12 y la salida %Q1.1.",
    ]
    for i, n in enumerate(notas):
        c.texto(25, 147 + i * 5, n, tam=2.0)
    return c


# --- Hidráulico ---

def hoja_grupo(m):
    c = Lienzo()
    marco(c, m, TIPO_H, 1, len(HOJAS_H), HOJAS_H[0])
    deposito(c, 25, 200, w=175, h=30, nombre="-Z0  Depósito 160 l", extra="Aceite HLP 46 · nivel y temperatura -B10 /eléctrico 5.8")
    # Aspiración - bomba - motor
    xb = col_x(2)
    tuberia(c, [(xb, 212), (xb, 190)])
    filtro(c, xb, 184, "-Z1", "Filtro de aspiración 125 µm", vertical=True)
    tuberia(c, [(xb, 179), (xb, 160)])
    bomba(c, xb, 153, "-P1", "Bomba de engranajes 25 cm3/rev")
    c.linea(xb - 7, 153, xb - 18, 153, g=0.25)
    c.linea(xb - 7, 154.5, xb - 18, 154.5, g=0.25)
    motor_h(c, xb - 24, 153.7, None)
    c.texto(xb - 24, 143, "-M1", tam=2.2, negrita=True, ancla="c")
    c.texto(xb - 24, 140, "7,5 kW  eléctrico /2.3", tam=1.7, ancla="c")
    tuberia(c, [(xb, 146), (xb, 110), (col_x(5.5) - 5, 110)])
    c.texto(xb + 2, 125, "P", tam=2.2, negrita=True)
    antirretorno(c, col_x(3), 110, "-V2", "Antirretorno 0,5 bar")
    # Limitadora
    xl = col_x(4)
    c.punto(xl, 110)
    tuberia(c, [(xl, 110), (xl, 130)])
    limitadora(c, xl, 136, "-V1", "Limitadora 180 bar")
    tuberia(c, [(xl, 142), (xl, 200)])
    retorno_tanque(c, xl, 197.5)
    # Manómetro
    xm = col_x(3.5)
    c.punto(xm, 110)
    tuberia(c, [(xm, 110), (xm, 95)])
    manometro(c, xm, 90, "-BP1", "Manómetro 0-250 bar")
    # Filtro de presión y salida a hoja 2
    filtro(c, col_x(5.5), 110, "-Z2", "Filtro de presión 10 µm")
    tuberia(c, [(col_x(5.5) + 5, 110), (395, 110)])
    destino(c, 395, 110, "P  /2.1")
    # Retorno con filtro y refrigerador
    tuberia(c, [(395, 150), (col_x(6.5), 150)])
    destino(c, 395, 150, "T  /2.1", izquierda=False)
    filtro(c, col_x(6), 150, "-Z3", "Filtro de retorno 25 µm")
    tuberia(c, [(col_x(6) - 5, 150), (col_x(5), 150), (col_x(5), 200)])
    retorno_tanque(c, col_x(5), 197.5)
    c.texto(col_x(5) + 2, 175, "T", tam=2.2, negrita=True)
    c.rect(col_x(6.7), 158, 22, 14, g=0.3)
    c.texto(col_x(6.7) + 11, 165, "-E2", tam=2.2, negrita=True, ancla="c")
    c.texto(col_x(6.7) + 11, 169, "Refrigerador", tam=1.6, ancla="c")
    c.texto(col_x(6.7), 177, "Ventilador -M2  eléctrico /2.4", tam=1.7)
    # Bomba de llenado
    xf = col_x(1)
    bomba(c, xf, 160, "-P2", None)
    c.texto(xf + 8, 168, "-P2", tam=2.2, negrita=True)
    c.texto(xf + 8, 171, "Llenado, motor -M3 eléctrico /2.6", tam=1.7)
    tuberia(c, [(xf, 167), (xf, 175), (xf + 10, 175), (xf + 10, 212)])
    tuberia(c, [(xf, 153), (xf, 140)])
    c.texto(xf + 2, 138, "desde bidón", tam=1.7)
    return c


def hoja_cilindro(m):
    c = Lienzo()
    marco(c, m, TIPO_H, 2, len(HOJAS_H), HOJAS_H[1])
    # Cilindro vertical dibujado en horizontal por espacio (vista de esquema)
    a, b = cilindro(c, col_x(3) - 20, 40, "-C1", "Cilindro principal Ø200/140 x 400  (150 t)")
    c.texto(col_x(3) + 75, 52, "-B1 arriba /eléctrico 5.3", tam=1.7)
    c.texto(col_x(3) + 75, 56, "-B2 abajo /eléctrico 5.4", tam=1.7)
    # Distribuidor 4/3
    A, B, P, T = valvula_43(c, col_x(3) - 18, 110, "-Y13", "-Y12", "elec. /6.3", "elec. /6.2",
                            "-V3  Distribuidor 4/3 NG10 centro cerrado")
    # A: distribuidor -> estranguladora -V4 -> cámara superior
    xv4 = col_x(2)
    tuberia(c, [A, (A[0], 100), (xv4, 100), (xv4, 66), (a[0], 66), (a[0], a[1])])
    estranguladora(c, xv4, 84, "-V4", "Velocidad de bajada")
    c.texto(xv4 - 4, 64, "A", tam=2.0, negrita=True)
    # B: distribuidor -> antirretorno pilotado -V5 -> cámara inferior
    tuberia(c, [B, (B[0], 90), (b[0], 90), (b[0], b[1])])
    c.texto(b[0] + 2, 88, "B", tam=2.0, negrita=True)
    antirretorno(c, b[0], 74, "-V5", "Antirretorno pilotado 1:3")
    tuberia(c, [(b[0] - 3, 74), (xv4, 74)], disc=True)
    c.punto(xv4, 74)
    # Entradas P y T desde hoja 1
    tuberia(c, [P, (P[0], 160), (30, 160)])
    tuberia(c, [T, (T[0], 170), (30, 170)])
    destino(c, 30, 160, "P  /1.8", izquierda=True)
    destino(c, 30, 170, "T  /1.8", izquierda=True)
    # Bajada rápida: 2/2 -Y14 entre A y T
    v_in, v_out = valvula_22(c, col_x(5) + 5, 120, "-Y14", "elec. /6.4", "-V6", "Bajada rápida (llenado del cilindro)")
    c.punto(A[0], 100)
    tuberia(c, [(A[0], 100), (v_in[0], 100), v_in])
    tuberia(c, [v_out, (v_out[0], 170), (T[0], 170)])
    c.punto(T[0], 170)
    # Presostato -B4 y manómetro -BP2 en la línea A
    xp = col_x(6.3)
    c.punto(v_in[0], 100)
    tuberia(c, [(v_in[0], 100), (col_x(7.3) - 4.5, 100)])
    c.punto(xp, 100)
    tuberia(c, [(xp, 100), (xp, 110)])
    presostato_h(c, xp, 115, "-B4", "Presostato 150 bar  eléctrico /5.5 y /4.6")
    manometro(c, col_x(7.3), 100, "-BP2", "Presión cámara A")
    c.texto(30, 200, "Secuencia: bajada rápida (-Y12 + -Y14) -> prensado (-Y12) -> descompresión -> subida (-Y13).", tam=2.0)
    c.texto(30, 206, "Si el cilindro no baja: comprobar tensión en -Y12 (salida %Q1.1, borne X2:12) y el antirretorno -V5.", tam=2.0)
    return c


def hoja_componentes(m):
    c = Lienzo()
    marco(c, m, TIPO_H, 3, len(HOJAS_H), HOJAS_H[2])
    filas = [
        ("-Z0", "Depósito de aceite", "160 l, HLP 46", "/1.2"),
        ("-Z1", "Filtro de aspiración", "125 µm", "/1.2"),
        ("-P1", "Bomba de engranajes", "25 cm3/rev, 180 bar", "/1.2"),
        ("-M1", "Motor de la bomba", "7,5 kW, eléctrico /2.3", "/1.1"),
        ("-V1", "Válvula limitadora", "Tarada a 180 bar", "/1.4"),
        ("-V2", "Antirretorno", "0,5 bar", "/1.3"),
        ("-BP1", "Manómetro", "0-250 bar, glicerina", "/1.4"),
        ("-Z2", "Filtro de presión", "10 µm con indicador", "/1.6"),
        ("-Z3", "Filtro de retorno", "25 µm", "/1.6"),
        ("-E2", "Refrigerador aire-aceite", "Ventilador -M2", "/1.7"),
        ("-P2", "Bomba de llenado", "Motor -M3", "/1.1"),
        ("-V3", "Distribuidor 4/3", "NG10, 24 V DC, -Y12/-Y13", "/2.3"),
        ("-Y12", "Electroválvula bajada", "24 V DC 30 W, %Q1.1", "/2.3"),
        ("-Y13", "Electroválvula subida", "24 V DC 30 W, %Q1.2", "/2.2"),
        ("-V4", "Estranguladora", "Velocidad de bajada", "/2.2"),
        ("-V5", "Antirretorno pilotado", "Relación 1:3", "/2.4"),
        ("-V6", "Válvula de bajada rápida", "2/2 NC, -Y14", "/2.5"),
        ("-Y14", "Electroválvula bajada rápida", "24 V DC 26 W, %Q1.3", "/2.5"),
        ("-B4", "Presostato", "Ajuste 150 bar", "/2.6"),
        ("-BP2", "Manómetro cámara A", "0-250 bar", "/2.7"),
        ("-C1", "Cilindro principal", "Ø200/140 x 400", "/2.3"),
    ]
    tabla(c, 30, 25, [("Ref.", 22), ("Descripción", 70), ("Datos", 70), ("Hoja/col.", 22)], filas, alto=6.2, tam=2.1)
    c.texto(240, 30, "Mantenimiento", tam=2.6, negrita=True)
    mant = [
        "Cambio de aceite: cada 4000 horas.",
        "Filtro -Z2: cambiar cuando el indicador marque rojo.",
        "Comprobar tarado de -V1 (180 bar) cada año.",
        "Purgar el cilindro -C1 tras cambiar juntas.",
    ]
    for i, t in enumerate(mant):
        c.texto(240, 37 + i * 5.5, t, tam=2.1)
    return c


# ---------------------------------------------------------------------------
# Segunda máquina, más sencilla: CIZALLA 3 (inventada), solo eléctrico
# ---------------------------------------------------------------------------

CIZALLA = {
    "carpeta": "cizalla-3",
    "titulo": "CIZALLA 3",
    "instalacion": "=B1",
    "ubicacion": "+C1",
    "notas": "Cizalla de chapa 3 m. Máquina inventada.",
}
HOJAS_CIZ = ["Portada e índice", "Potencia y mando"]


def hoja_cizalla(m):
    c = Lienzo()
    marco(c, m, TIPO_E, 2, len(HOJAS_CIZ), HOJAS_CIZ[1])
    yL = [30, 35, 40]
    for nombre, y in zip(("L1", "L2", "L3"), yL):
        bus(c, y, 30, 200, nombre, final=None)
    cx = col_x(2)
    xs = [cx - 5, cx, cx + 5]
    for x, y in zip(xs, yL):
        c.punto(x, y)
        hilo(c, x, y, x, 60)
    interruptor_polos(c, xs, 60, "-Q2", "Guardamotor 6-10 A", alto=14)
    for x in xs:
        hilo(c, x, 74, x, 84)
    interruptor_polos(c, xs, 84, "-KM3", "/2.6", alto=14, magneto=False)
    for i, (x, b) in enumerate(zip(xs, ("X1:1", "X1:2", "X1:3"))):
        yb = 116 + 4 * i  # escalonados para que no se pisen las etiquetas
        hilo(c, x, 98, x, yb)
        borne(c, x, yb, b)
        hilo(c, x, yb + 1, x, 140)
    motor(c, cx, 140, "-M1", "Motor de la cuchilla 4 kW")
    # mando
    y24, y0 = 30, 225
    bus(c, y24, 230, 395, "24V")
    bus(c, y0, 230, 395, "0V")
    x = col_x(5.5)
    c.punto(x, y24)
    hilo(c, x, y24, x, 50)
    pulsador(c, x, 50, "-S1", "Seta de emergencia", nc=True, seta=True, bornes=("11", "12"))
    hilo(c, x, 62, x, 80)
    pulsador(c, x, 80, "-S2", "Pedal de corte")
    hilo(c, x, 92, x, 110)
    borne(c, x, 110, "X1:15")
    hilo(c, x, 111, x, 150)
    bobina(c, x, 150, "-KM3", "Motor cuchilla", espejo=[("1-2", "na", "/2.2"), ("3-4", "na", "/2.2"), ("5-6", "na", "/2.3")])
    hilo(c, x, 163, x, y0)
    c.punto(x, y0)
    x = col_x(7.5)
    c.punto(x, y24)
    hilo(c, x, y24, x, 80)
    final_carrera(c, x, 80, "-B3", "Pisador abajo")
    hilo(c, x, 92, x, 150)
    bobina_valvula(c, x, 150, "-Y1", "Pisador hidráulico")
    hilo(c, x, 163, x, y0)
    c.punto(x, y0)
    return c


def main():
    otras_e = ["prensa-15/hidraulico.pdf  (Esquema hidráulico, 3 hojas)"]
    otras_h = ["prensa-15/electrico.pdf  (Esquema eléctrico, 7 hojas)"]
    electrico = [
        hoja_portada(PRENSA, TIPO_E, HOJAS_E, otras_e),
        hoja_potencia(PRENSA),
        hoja_mando_24v(PRENSA),
        hoja_contactores(PRENSA),
        hoja_entradas(PRENSA),
        hoja_salidas(PRENSA),
        hoja_regleteros(PRENSA),
    ]
    hidraulico = [hoja_grupo(PRENSA), hoja_cilindro(PRENSA), hoja_componentes(PRENSA)]
    # La portada del hidráulico ya es la hoja del grupo; el índice va en el cajetín.
    escribir_pdf(RAIZ / "prensa-15" / "electrico.pdf", electrico,
                 "Prensa hidráulica 15 - Esquema eléctrico (ejemplo ficticio)")
    escribir_pdf(RAIZ / "prensa-15" / "hidraulico.pdf", hidraulico,
                 "Prensa hidráulica 15 - Esquema hidráulico (ejemplo ficticio)")
    cizalla = [hoja_portada(CIZALLA, TIPO_E, HOJAS_CIZ, []), hoja_cizalla(CIZALLA)]
    escribir_pdf(RAIZ / "cizalla-3" / "electrico.pdf", cizalla,
                 "Cizalla 3 - Esquema eléctrico (ejemplo ficticio)")
    for p in sorted(RAIZ.glob("*/*.pdf")):
        print(f"{p.relative_to(RAIZ)}: {p.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
