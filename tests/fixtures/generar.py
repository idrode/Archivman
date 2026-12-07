#!/usr/bin/env python3
"""Genera los PDFs de prueba INVENTADOS de tests/fixtures/data y la lista
tests/fixtures/esperado.tsv con en qué página está cada cosa.

Solo usa la librería estándar. Uso: python3 tests/fixtures/generar.py
La salida es siempre la misma (semilla fija).

Cada página es una lista de líneas; una lista vacía es una página sin texto
(simula un escaneo). Cada línea es una lista de fragmentos: texto libre (str)
o una referencia R(...) / palabra W(...) que declara explícitamente qué
búsquedas deben encontrarla. El texto libre NO debe contener ninguno de los
términos vigilados: así esperado.tsv es correcto por construcción.

Columnas de esperado.tsv: consulta, modo, maquina, archivo, pagina
  modo = exacto     -> la búsqueda devuelve exactamente esas páginas
  modo = primeros   -> esas páginas son los primeros resultados
  modo = sin-texto  -> la página no tiene texto (consulta = "-")
"""

import random
from pathlib import Path

RAIZ = Path(__file__).resolve().parent
DATOS = RAIZ / "data"
ESPERADO = RAIZ / "esperado.tsv"


class R:
    """Referencia o palabra vigilada: texto en el PDF + búsquedas que la encuentran."""

    def __init__(self, texto: str, *busquedas: str):
        self.texto = texto
        self.busquedas = busquedas or (texto,)


W = R  # palabra vigilada (misma mecánica)

# Qué búsquedas deben encontrar cada referencia. Aquí está la especificación.
REFS = {
    "-KM3": ("KM3",),
    "-KM30": ("KM30",),
    "-KM3:A1": ("KM3:A1", "KM3"),
    "-KM30:A1": ("KM30:A1", "KM30"),
    "=A1+P2-KM3": ("=A1+P2-KM3", "+P2-KM3", "KM3"),
    "=A1+P2-KM30": ("=A1+P2-KM30", "+P2-KM30", "KM30"),
    "X1:15": ("X1:15", "X1"),
    "X1:150": ("X1:150", "X1"),
    "X1:1": ("X1:1", "X1"),
    "Y12": ("Y12",),
    "Y120": ("Y120",),
    "Y1": ("Y1",),
    "Q1.2": ("Q1.2",),
    "Q1.20": ("Q1.20",),
    "Q12": ("Q12",),
    "%Q1.2": ("%Q1.2", "Q1.2"),
    "%Q1.20": ("%Q1.20", "Q1.20"),
    "%I0.0": ("%I0.0", "I0.0"),
    "%I0.1": ("%I0.1", "I0.1"),
    "15": ("15",),
    # Únicas: aparecen en una sola página de todo el conjunto
    "-KA97": ("KA97",),
    "Y88": ("Y88",),
    "S4.7": ("S4.7",),
    "%M12.3": ("%M12.3", "M12.3"),
    "=B2+P9-KM7": ("=B2+P9-KM7", "KM7"),
    "X9:42": ("X9:42", "X9"),
}


def ref(texto: str) -> R:
    return R(texto, *REFS[texto])


EV_ES = ("electrovalvula",)
EV_FR = ("electrovanne",)


def ev_es(texto: str = "electroválvula") -> R:
    return W(texto, *EV_ES)


def ev_fr(texto: str = "électrovanne") -> R:
    return W(texto, *EV_FR)


# --------------------------------------------------------------------------
# PDF largo: nave-norte/esquemas-nave.pdf (200 páginas, 5 máquinas)
# --------------------------------------------------------------------------

MAQUINAS = [
    # nombre, idioma, búsqueda de máquina vigilada (modo primeros)
    ("PRENSA 15", "es", "prensa 15"),
    ("PRENSA 5", "es", "prensa 5"),
    ("PRESSE 51", "fr", None),
    ("CIZALLA 3", "es", None),
    ("PLIEUSE 12", "fr", None),
]
HOJAS_POR_MAQUINA = 40
PAGINAS_EN_BLANCO = {9, 47, 88, 120, 163, 199}
UNICAS = {
    13: ["Contactor auxiliar ", ref("-KA97"), " solo en esta hoja"],
    33: ["Borne de prueba ", ref("X9:42"), " para el técnico"],
    57: [ev_es(), " de purga ", ref("Y88")],
    101: ["Fin de course ", ref("S4.7"), " position haute"],
    95: ["Appliquer du ", W("dégrippant", "dégrippant", "degrippant"), " sur l'axe"],
    130: ["Revisar el ", W("muñón", "muñón", "munon"), " del eje de la cuchilla"],
    140: ["Marca interna del autómata ", ref("%M12.3")],
    177: ["Contacteur ", ref("=B2+P9-KM7"), " de l'armoire secondaire"],
}

POOL = {
    "km": [("-KM3", 6), ("-KM30", 3), ("-KM3:A1", 2), ("-KM30:A1", 1),
           ("=A1+P2-KM3", 2), ("=A1+P2-KM30", 1)],
    "x": [("X1:15", 5), ("X1:150", 2), ("X1:1", 2)],
    "y": [("Y12", 5), ("Y120", 2), ("Y1", 2)],
    "q": [("Q1.2", 4), ("Q1.20", 2), ("Q12", 2)],
    "plc_out": [("%Q1.2", 3), ("%Q1.20", 1)],
    "plc_in": [("%I0.0", 3), ("%I0.1", 1)],
    "caudal": [("15", 1), ("20", 1), ("25", 1), ("30", 1)],
}

PLANTILLAS = {
    ("es", "electrico"): [
        ["Contactor ", "km", " del motor principal"],
        ["Bobina de ", "km", " alimentada a 24 V DC"],
        ["Borne ", "x", " hacia la caja de conexiones"],
        ["Interruptor automático ", "q", " protege el circuito de mando"],
        ["Salida de autómata ", "plc_out", " activa la ", "ev", " ", "y"],
        ["Entrada ", "plc_in", " confirma presión en el circuito"],
        ["Relé térmico asociado a ", "km", ", rearme manual"],
        ["Cable de 2,5 mm2 desde ", "x", " hasta ", "km"],
        ["Ver detalle en la hoja siguiente"],
    ],
    ("es", "hidraulico"): [
        ["ev", " ", "y", " controla la bajada del cilindro"],
        ["Caudal de la bomba ", "caudal", " l/min"],
        ["Presión de tarado 180 bar en la válvula de seguridad"],
        ["Mando eléctrico de ", "y", " desde ", "plc_out"],
        ["Filtro de retorno, revisar cada 500 horas"],
        ["Presostato de confirmación conectado a ", "plc_in"],
    ],
    ("fr", "electrico"): [
        ["Contacteur ", "km", " du moteur principal"],
        ["Bobine de ", "km", " alimentée en 24 V DC"],
        ["Bornier ", "x", " vers la boîte de jonction"],
        ["Disjoncteur ", "q", " protège le circuit de commande"],
        ["Sortie automate ", "plc_out", " pilote l'", "ev", " ", "y"],
        ["Entrée ", "plc_in", " confirme la pression du circuit"],
        ["Voir détail au folio suivant"],
    ],
    ("fr", "hidraulico"): [
        ["ev", " ", "y", " commande la descente du vérin"],
        ["Débit de la pompe ", "caudal", " l/min"],
        ["Pression de tarage 180 bar sur le limiteur"],
        ["Commande électrique de ", "y", " depuis ", "plc_out"],
        ["Pressostat de contrôle relié à ", "plc_in"],
    ],
}

CABECERA = {
    ("es", "electrico"): "{maq} – Esquema eléctrico – Hoja {n}/20",
    ("es", "hidraulico"): "{maq} – Esquema hidráulico – Hoja {n}/20",
    ("fr", "electrico"): "{maq} – Schéma électrique – Folio {n}/20",
    ("fr", "hidraulico"): "{maq} – Schéma hydraulique – Folio {n}/20",
}


def elegir(azar: random.Random, hueco: str) -> str:
    textos, pesos = zip(*POOL[hueco])
    return azar.choices(textos, pesos)[0]


def rellenar(azar: random.Random, plantilla: list[str], idioma: str) -> list:
    linea = []
    for i, trozo in enumerate(plantilla):
        if trozo == "ev":
            inicio = i == 0
            if idioma == "es":
                linea.append(ev_es("Electroválvula" if inicio else "electroválvula"))
            else:
                linea.append(ev_fr("Électrovanne" if inicio else "électrovanne"))
        elif trozo in POOL:
            texto = elegir(azar, trozo)
            linea.append(ref(texto) if texto in REFS else texto)
        else:
            linea.append(trozo)
    return linea


def pdf_largo() -> tuple[list[list[list]], list[set[str]]]:
    """Devuelve páginas y, por página, las búsquedas de máquina (modo primeros)."""
    azar = random.Random(20261207)
    paginas, maquina_de = [], []
    num = 0
    for nombre, idioma, busqueda in MAQUINAS:
        numero = nombre.split()[-1]
        for hoja in range(HOJAS_POR_MAQUINA):
            num += 1
            if num in PAGINAS_EN_BLANCO:
                paginas.append([])
                maquina_de.append(set())
                continue
            tipo = "electrico" if hoja < 20 else "hidraulico"
            cab = CABECERA[(idioma, tipo)].format(
                maq=nombre.split()[0], n=hoja % 20 + 1)
            # el número de máquina va como referencia vigilada ("15" suelto)
            cabecera = [cab.split(" – ")[0] + " ",
                        ref("15") if numero == "15" else numero,
                        " – " + cab.split(" – ", 1)[1]]
            lineas = [cabecera]
            opciones = PLANTILLAS[(idioma, tipo)]
            for plantilla in azar.sample(opciones, min(len(opciones), azar.randint(4, 6))):
                lineas.append(rellenar(azar, plantilla, idioma))
            if num in UNICAS:
                lineas.append(UNICAS[num])
            paginas.append(lineas)
            maquina_de.append({busqueda} if busqueda else set())
    return paginas, maquina_de


# --------------------------------------------------------------------------
# PDFs pequeños (una carpeta = una máquina)
# --------------------------------------------------------------------------

PEQUENOS = {
    "prensa-15/electrico.pdf": [
        [
            ["PRENSA ", ref("15"), " - ESQUEMA ELECTRICO"],
            ["Hoja 1: Alimentación general"],
            ["Interruptor general ", ref("Q1.2"), "  400 V  32 A"],
            ["Contactor de línea ", ref("-KM3"), " (bobina 24 V DC)"],
        ],
        [
            ["Hoja 2: Mando"],
            ["Pulsador de emergencia -S1 en serie con relé de seguridad -K15"],
            ["La bobina de ", ref("-KM3"), " se alimenta desde el borne ", ref("X1:15")],
        ],
        [
            ["Hoja 3: Motor bomba hidráulica"],
            ["Motor -M1  7,5 kW, guardamotor -Q2"],
            ["Ver esquema hidráulico, ", ev_es(), " ", ref("Y12")],
        ],
    ],
    "prensa-15/hidraulico.pdf": [
        [
            ["PRENSA ", ref("15"), " - ESQUEMA HIDRAULICO"],
            ["Grupo de presión: bomba de engranajes ", ref("15"), " l/min"],
            ["Válvula de presión máxima 180 bar"],
        ],
        [
            [ev_es("Electroválvula"), " ", ref("Y12"), ": bajada rápida del cilindro"],
            [ev_fr("Électrovanne"), " ", ref("Y12"), " (référence fabricant)"],
            ["Presostato -B4 ajustado a 150 bar"],
        ],
    ],
    "presse-07/schema.pdf": [
        [
            ["PRESSE 07 - SCHÉMA ÉLECTRIQUE"],
            ["Sectionneur général ", ref("Q1.2")],
            ["Contacteur de ligne ", ref("-KM3"), ", ", ev_fr(), " de sécurité ", ref("Y12")],
        ],
        [],  # página escaneada (sin texto)
        [
            ["Défaut fréquent : pressostat -B4 déréglé"],
            ["Vérifier le câblage du relais -K15"],
        ],
    ],
    "prensa-5/electrico.pdf": [
        [
            ["PRENSA 5 - ESQUEMA ELECTRICO"],
            ["Contactor principal ", ref("-KM30")],
            ["Borne ", ref("X1:150"), " hacia el pupitre"],
        ],
        [
            ["Salida ", ref("%Q1.2"), " activa la ", ev_es(), " ", ref("Y120")],
            ["Contactor ", ref("=A1+P2-KM3"), " en el armario de la prensa"],
        ],
    ],
}

# Búsquedas de máquina (modo primeros) para las carpetas pequeñas
MAQUINA_CARPETA = {"prensa-15": "prensa 15", "prensa-5": "prensa 5"}
# Los tokens del nombre de carpeta también se buscan (p. ej. "15" en prensa-15)
VIGILADOS_CARPETA = {"prensa-15": ("15",)}


# --------------------------------------------------------------------------
# Escritura de PDF mínimo (Helvetica, WinAnsiEncoding)
# --------------------------------------------------------------------------

def texto_linea(linea: list) -> str:
    return "".join(t.texto if isinstance(t, R) else t for t in linea)


def busquedas_pagina(lineas: list) -> set[str]:
    return {b for linea in lineas for t in linea if isinstance(t, R) for b in t.busquedas}


def escapar(texto: str) -> bytes:
    datos = texto.encode("cp1252")
    return datos.replace(b"\\", b"\\\\").replace(b"(", b"\\(").replace(b")", b"\\)")


def contenido(lineas: list) -> bytes:
    if not lineas:
        return b""
    partes = [b"BT /F1 12 Tf 16 TL 50 780 Td"]
    for linea in lineas:
        partes.append(b"(" + escapar(texto_linea(linea)) + b") Tj T*")
    partes.append(b"ET")
    return b"\n".join(partes)


def pdf(paginas: list) -> bytes:
    n = len(paginas)
    # 1 catálogo, 2 páginas, 3 fuente, luego (página, contenido) por cada hoja
    objetos: list[bytes] = [b"", b"", b"<< /Type /Font /Subtype /Type1 "
                            b"/BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"]
    hijos = []
    for i, lineas in enumerate(paginas):
        num_pag, num_cont = 4 + 2 * i, 5 + 2 * i
        hijos.append(f"{num_pag} 0 R".encode())
        objetos.append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
            f"/Resources << /Font << /F1 3 0 R >> >> /Contents {num_cont} 0 R >>".encode()
        )
        flujo = contenido(lineas)
        objetos.append(
            f"<< /Length {len(flujo)} >>\nstream\n".encode() + flujo + b"\nendstream"
        )
    objetos[0] = b"<< /Type /Catalog /Pages 2 0 R >>"
    objetos[1] = (b"<< /Type /Pages /Kids [" + b" ".join(hijos)
                  + f"] /Count {n} >>".encode())

    salida = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    posiciones = []
    for i, obj in enumerate(objetos, start=1):
        posiciones.append(len(salida))
        salida += f"{i} 0 obj\n".encode() + obj + b"\nendobj\n"
    xref = len(salida)
    salida += f"xref\n0 {len(objetos) + 1}\n0000000000 65535 f \n".encode()
    for p in posiciones:
        salida += f"{p:010d} 00000 n \n".encode()
    salida += (f"trailer\n<< /Size {len(objetos) + 1} /Root 1 0 R >>\n"
               f"startxref\n{xref}\n%%EOF\n").encode()
    return bytes(salida)


def main() -> None:
    filas: set[tuple[str, str, str, str, int]] = set()
    pdfs = dict(PEQUENOS)
    largo, maquina_de = pdf_largo()
    pdfs["nave-norte/esquemas-nave.pdf"] = largo

    for ruta, paginas in sorted(pdfs.items()):
        carpeta, archivo = ruta.split("/", 1)
        for n, lineas in enumerate(paginas, start=1):
            if not lineas:
                filas.add(("-", "sin-texto", carpeta, archivo, n))
                continue
            busquedas = busquedas_pagina(lineas) | set(VIGILADOS_CARPETA.get(carpeta, ()))
            for b in busquedas:
                filas.add((b, "exacto", carpeta, archivo, n))
            maquinas = set(maquina_de[n - 1]) if ruta.startswith("nave-norte/") else set()
            if carpeta in MAQUINA_CARPETA:
                maquinas.add(MAQUINA_CARPETA[carpeta])
            for m in maquinas:
                filas.add((m, "primeros", carpeta, archivo, n))
        destino = DATOS / ruta
        destino.parent.mkdir(parents=True, exist_ok=True)
        destino.write_bytes(pdf(paginas))
        print(f"{ruta}: {len(paginas)} páginas")

    with ESPERADO.open("w", encoding="utf-8") as f:
        f.write("# Generado por generar.py; no editar a mano\n")
        f.write("consulta\tmodo\tmaquina\tarchivo\tpagina\n")
        for fila in sorted(filas):
            f.write("\t".join(map(str, fila)) + "\n")
    print(f"{ESPERADO.name}: {len(filas)} filas")


if __name__ == "__main__":
    main()
