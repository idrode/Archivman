#!/usr/bin/env python3
"""Genera los PDFs de prueba INVENTADOS de tests/fixtures/data y la lista
tests/fixtures/esperado.tsv con en qué página está cada cosa.

Solo usa la librería estándar y `pdftoppm` (para el PDF escaneado).
Uso: python3 tests/fixtures/generar.py           (todo)
     python3 tests/fixtures/generar.py lectura   (solo tests/fixtures/lectura)
     python3 tests/fixtures/generar.py carpetas  (solo tests/fixtures/carpetas)
     python3 tests/fixtures/generar.py parciales (solo tests/fixtures/parciales)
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
import subprocess
import tempfile
import zlib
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
    # Plegadora 12 (estilo EPLAN): contactor y direcciones de Allen-Bradley
    "-KM8": ("KM8",),
    "I:13.1/11": ("I:13.1/11", "I:13.1", "I:13", "I:"),
    "I:13.10/2": ("I:13.10/2", "I:13.10", "I:13", "I:"),
    # Canal con letras y signo, como en los esquemas reales
    "I:2.1/A+": ("I:2.1/A", "I:2.1", "I:2", "I:"),
    "I:20.1/A+": ("I:20.1/A", "I:20.1", "I:20", "I:"),
    # Código con barras de hidráulico: por tramos, nunca el número suelto
    "M4/EV/3A": ("M4/EV/3A", "M4", "M4/EV", "EV", "EV/3A"),
    "M4/EV/30": ("M4/EV/30", "M4", "M4/EV", "EV", "EV/30"),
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


def cajetin(titulo: str) -> list:
    """Cajetín como lo saca pdftotext de EPLAN: etiqueta y «: título» en
    líneas seguidas."""
    return [["Drawer : tecnico"], ["Page Denomination"], [": " + titulo], ["Drawing n QE0012"]]


# Carpeta SIN guion. La referencia -KM8 sale una vez en su hoja de esquema y
# muchas más en las listas (índice, interconexión, cables, bornes): el esquema
# debe salir primero. «pump» aparece más en el texto de la hoja de PLC que en
# la hoja titulada «Hydraulic Pump Unit»: debe ganar la del título.
PEQUENOS["plegadora12/esquema.pdf"] = [
    [  # 1: índice
        ["Page Index"],
        ["2 Motors"], ["3 Hydraulic Pump Unit"], ["4 PLC diagram"],
        ["5 Interconnect diagram"], ["7 Cable Overview"], ["8 Lista de bornes"],
        *cajetin("Table of contents"),
    ],
    [  # 2: esquema del motor
        ["Main motor 22 kW"],
        ["Contactor ", ref("-KM8"), " star delta"],
        *cajetin("Motors"),
    ],
    [  # 3: grupo hidráulico, «pump» solo en el título
        ["Rexroth unit, proportional control"],
        ["Supply 24 V DC"],
        ["Solenoid valve ", ref("M4/EV/3A"), " and ", ref("M4/EV/30")],
        *cajetin("Hydraulic Pump Unit"),
    ],
    [  # 4: PLC, «pump» tres veces en el texto
        ["Input card slot 13"],
        [ref("I:13.1/11"), " pump pressure switch"],
        [ref("I:13.10/2"), " pump running"],
        ["Fault: pump overload"],
        [ref("I:20.1/A+"), " spare"],  # parecida a I:2, en otra hoja
        *cajetin("PLC diagram"),
    ],
    [  # 5: entradas analógicas, canal con letras y signo (I:2.1/A+)
        ["Analog card slot 2"],
        [ref("I:2.1/A+"), " position sensor"],
        *cajetin("Analog Input"),
    ],
    *[
        [  # 6, 7: interconexión, -KM8 muchas veces
            *[["Wire ", str(w), " from ", ref("-KM8"), " to cabinet"] for w in range(5)],
            *cajetin("Interconnect diagram"),
        ]
        for _ in range(2)
    ],
    [  # 8: lista de cables
        *[["Cable W", str(w), " ", ref("-KM8")] for w in range(3)],
        *cajetin("Cable Overview"),
    ],
    [  # 9: cajetín en español y en la misma línea
        *[["Borne ", str(w), " ", ref("-KM8")] for w in range(4)],
        ["Denominación de página: Lista de bornes"],
    ],
    [  # 10: título con guion (EPLAN pone U+00AD; con esta fuente pdftotext da «-»)
        ["Sensor for detached part"],
        *cajetin("Butt­end Detached"),
    ],
]

# Búsquedas de máquina (modo primeros) para las carpetas pequeñas
MAQUINA_CARPETA = {
    "prensa-15": "prensa 15",
    "prensa-5": "prensa 5",
    "plegadora12": "plegadora 12",
}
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


A4 = (595, 842)
# Hojas A3 apaisadas, como los esquemas EPLAN reales: en el móvil, ajustadas
# al ancho, se ven varias a la vez (el lector debe centrar la buena).
A3_APAISADO = (1191, 842)
APAISADOS = {"plegadora12/esquema.pdf"}


def pdf(paginas: list, page_mode: str | None = None, tamano: tuple = A4) -> bytes:
    """page_mode: como /PageMode del catálogo (p. ej. "UseThumbs"). Muchos
    manuales reales lo llevan y piden abrir el visor con el panel lateral."""
    return pdf_flujos([contenido(lineas) for lineas in paginas], page_mode, tamano)


def pdf_flujos(flujos: list[bytes], page_mode: str | None = None,
               tamano: tuple = A4) -> bytes:
    """PDF con Helvetica y un flujo de contenido por página."""
    n = len(flujos)
    # 1 catálogo, 2 páginas, 3 fuente, luego (página, contenido) por cada hoja
    objetos: list[bytes] = [b"", b"", b"<< /Type /Font /Subtype /Type1 "
                            b"/BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"]
    hijos = []
    for i, flujo in enumerate(flujos):
        num_pag, num_cont = 4 + 2 * i, 5 + 2 * i
        hijos.append(f"{num_pag} 0 R".encode())
        objetos.append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {tamano[0]} {tamano[1]}] "
            f"/Resources << /Font << /F1 3 0 R >> >> /Contents {num_cont} 0 R >>".encode()
        )
        objetos.append(
            f"<< /Length {len(flujo)} >>\nstream\n".encode() + flujo + b"\nendstream"
        )
    modo = f" /PageMode /{page_mode}" if page_mode else ""
    objetos[0] = f"<< /Type /Catalog /Pages 2 0 R{modo} >>".encode()
    objetos[1] = (b"<< /Type /Pages /Kids [" + b" ".join(hijos)
                  + f"] /Count {n} >>".encode())
    return serializar(objetos)


# --------------------------------------------------------------------------
# PDF escaneado: una página que es solo una imagen (como una fotocopia).
# Sin OCR no tiene texto; con OCR deben encontrarse estas referencias,
# incluida la que va en vertical (texto de abajo arriba, típico de esquemas).
# --------------------------------------------------------------------------

ESCANEADO = "escaneos/fotocopia.pdf"
ESCANEO_LINEAS = [
    "FOTOCOPIA GRUPO HIDRAULICO",
    "Valvula Y77 bajada rapida",
    "Contactor -KM9 bomba",
    "Presostato B9 180 bar",
]
ESCANEO_VERTICAL = "Final carrera -S55"


def flujo_escaneo() -> bytes:
    partes = [b"BT /F1 26 Tf 40 TL 1 0 0 1 50 760 Tm"]
    for linea in ESCANEO_LINEAS:
        partes.append(b"(" + escapar(linea) + b") Tj T*")
    partes.append(b"ET")
    # Girado 90 grados: se lee de abajo arriba
    partes.append(b"BT /F1 26 Tf 0 1 -1 0 520 120 Tm (" + escapar(ESCANEO_VERTICAL) + b") Tj ET")
    return b"\n".join(partes)


def pdf_escaneado() -> bytes:
    """Dibuja la página con texto, la pasa a imagen gris con pdftoppm y la
    mete como única imagen de un PDF nuevo (sin nada de texto)."""
    with tempfile.TemporaryDirectory() as tmp:
        origen = Path(tmp) / "origen.pdf"
        origen.write_bytes(pdf_flujos([flujo_escaneo()]))
        subprocess.run(["pdftoppm", "-r", "150", "-gray", "-singlefile",
                        str(origen), str(Path(tmp) / "img")], check=True)
        pgm = (Path(tmp) / "img.pgm").read_bytes()
    # pdftoppm escribe la cabecera "P5\n<ancho> <alto>\n255\n"
    cab, medidas, maximo, pixeles = pgm.split(b"\n", 3)
    assert cab == b"P5" and maximo == b"255", "PGM inesperado"
    ancho, alto = map(int, medidas.split())
    datos = zlib.compress(pixeles[: ancho * alto], 9)
    contenido_pag = b"q 595 0 0 842 0 0 cm /Im1 Do Q"
    objetos = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
        b"/Resources << /XObject << /Im1 5 0 R >> >> /Contents 4 0 R >>",
        f"<< /Length {len(contenido_pag)} >>\nstream\n".encode() + contenido_pag + b"\nendstream",
        f"<< /Type /XObject /Subtype /Image /Width {ancho} /Height {alto} "
        f"/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode "
        f"/Length {len(datos)} >>\nstream\n".encode() + datos + b"\nendstream",
    ]
    return serializar(objetos)


# --------------------------------------------------------------------------
# Referencias cruzadas: cruzadas/linea-8/esquema.pdf, en su propia carpeta de
# datos para no cambiar lo que esperan los demás tests. Texto colocado donde
# va en un plano real (A3 apaisado), porque las marcas se asignan a su
# referencia por la posición. La hoja del cajetín («Page») NO es la página
# del PDF: delante van una portada y un índice.
#
#   pág. PDF  hoja  contenido
#   1         -     portada (sin número de hoja)
#   2         -     índice
#   3         10    potencia: -KM1 con /12.4 debajo
#   4         11    tarjeta: I:5.2- //13.05 y I:5.3- //13.07 en la misma
#                   línea; I:5.4-//13.08 pegado en una sola palabra
#   5         12    mando: bobina -KM1 y su tabla de contactos (/10.2 ×3, /13.3)
#   6         13    sensores: vuelta I:5.2 //11.02 y I:5.3 //11.02; -KM1 /12.4;
#                   -S9 /99.1 (hoja que no existe); //11.05 suelta (sin
#                   referencia). Número de hoja en la misma línea: «Page 13».
# --------------------------------------------------------------------------

CRUZADAS = "cruzadas/linea-8/esquema.pdf"


def flujo_colocado(textos: list[tuple[float, float, str]], alto: float,
                   tam: float = 9) -> bytes:
    """Textos en (x, y) con y medida desde ARRIBA, como se ve la hoja."""
    partes = []
    for x, y, s in textos:
        partes.append(f"BT /F1 {tam} Tf 1 0 0 1 {x} {alto - y} Tm (".encode()
                      + escapar(s) + b") Tj ET")
    return b"\n".join(partes)


def cajetin_cruzadas(hoja: int | None, titulo: str, en_linea: bool = False) -> list:
    """Cajetín abajo: aviso, denominación y número de hoja bajo «Page» (o al
    lado, con en_linea). «Page Denomination» no debe tomarse por el número."""
    t = [
        (40, 800, "EJEMPLO FICTICIO - DATOS INVENTADOS"),
        (700, 790, "Page Denomination"),
        (700, 805, f": {titulo}"),
    ]
    if hoja is not None:
        if en_linea:
            t.append((1080, 790, f"Page {hoja}"))
        else:
            t += [(1080, 790, "Page"), (1080, 805, str(hoja))]
    return t


def pdf_cruzadas() -> bytes:
    alto = A3_APAISADO[1]
    hojas = [
        [(300, 300, "LINEA 8 - ESQUEMA ELECTRICO"), (300, 320, "Portada")]
        + cajetin_cruzadas(None, "Portada"),
        [(100, 100, "10  Potencia"), (100, 115, "11  Entradas PLC"),
         (100, 130, "12  Mando"), (100, 145, "13  Sensores")]
        + cajetin_cruzadas(None, "Table of contents"),
        [(200, 200, "-Q1"), (300, 200, "-KM1"), (300, 212, "/12.4"),
         (400, 300, "Motor bomba -M1")]
        + cajetin_cruzadas(10, "Potencia"),
        [(100, 100, "Tarjeta entradas -A5"),
         (150, 200, "I:5.2- //13.05"), (150, 230, "I:5.3- //13.07"),
         (150, 260, "I:5.4-//13.08")]
        + cajetin_cruzadas(11, "Entradas PLC"),
        [(400, 200, "-KM1"), (400, 212, "Contactor bomba"),
         (395, 260, "1-2   NA   /10.2"), (395, 272, "3-4   NA   /10.2"),
         (395, 284, "5-6   NA   /10.2"), (395, 296, "13-14 NA   /13.3")]
        + cajetin_cruzadas(12, "Mando"),
        [(150, 180, "-B5 Presostato"), (150, 195, "I:5.2 //11.02"),
         (150, 240, "-B6 Termostato"), (150, 255, "I:5.3 //11.02"),
         (500, 200, "-KM1"), (500, 212, "/12.4"),
         (700, 300, "-S9 /99.1"), (900, 400, "//11.05")]
        + cajetin_cruzadas(13, "Sensores", en_linea=True),
    ]
    return pdf_flujos([flujo_colocado(h, alto) for h in hojas], tamano=A3_APAISADO)


# --------------------------------------------------------------------------
# Documentos de funcionamiento (carpeta lectura/ de cada máquina): solo se
# buscan por los elementos. Van en su propia carpeta de datos para no tocar
# esperado.tsv; los comprueba tests/lectura.rs.
# --------------------------------------------------------------------------

LECTURA = {
    "prensa-15/electrico.pdf": [
        ["Mando de bajada", "Electrovalvula bajada Y12", "Contactor -KM3"],
        ["Seguridades", "Rele de seguridad -KA1", "Cortina -B4"],
    ],
    "prensa-15/lectura/funcionamiento.pdf": [
        ["FUNCIONAMIENTO DE LA PRENSA",
         "Al pulsar S1 se activa la electrovalvula Y12",
         "y el cilindro baja a presion maxima."],
        ["Ciclo de subida", "La electrovalvula Y13 sube el cilindro.",
         "Espera de 15 segundos arriba."],
        ["Grupo hidraulico", "La bomba arranca con la presion baja."],
    ],
    "prensa-15/lectura/seguridades.pdf": [
        ["SEGURIDADES", "La cortina -B4 corta el rele -KA1",
         "y desactiva Y12 y Y13."],
    ],
    "prensa-5/electrico.pdf": [
        ["Electrovalvula Y12 del carro"],
    ],
    "prensa-5/Lectura/manual.pdf": [
        ["Manual de la prensa 5", "Y12 baja el carro."],
    ],
}


# --------------------------------------------------------------------------
# Máquinas con partes en subcarpetas (prensa-15/puller/variadores/): el mismo
# elemento y los mismos nombres de carpeta en varios sitios. También en su
# propia carpeta de datos; los comprueba tests/carpetas.rs.
# --------------------------------------------------------------------------

CARPETAS = {
    "prensa-15/electrico.pdf": [
        ["Cuadro general", "Electrovalvula Y12"],
    ],
    "prensa-15/estiradora/electrico.pdf": [
        ["Mando de la cinta", "Electrovalvula Y12"],
        ["Motor de la cinta", "Contactor -KM3"],
    ],
    "prensa-15/puller/electrico.pdf": [
        ["Mando del carro", "Electrovalvula Y12"],
        ["Convertidor -U1", "Rampa de aceleracion"],
    ],
    # Por el contenido no se sabe qué es: lo dice su carpeta
    "prensa-15/puller/variadores/altivar.pdf": [
        ["Parametro P0304", "Tension nominal"],
        ["Rampa de aceleracion", "Rampa de frenado", "Rampa rapida", "Entrada Y12"],
        ["Codigos de fallo", "Sobrecorriente F0001"],
    ],
    "prensa-15/puller/lectura/ciclo.pdf": [
        ["Ciclo del carro", "Con Y12 el carro avanza despacio."],
        ["Final del ciclo", "El carro vuelve solo."],
    ],
    "prensa-5/puller/electrico.pdf": [
        ["Carro de la otra prensa", "Electrovalvula Y12"],
    ],
}


# --------------------------------------------------------------------------
# Referencias con el número de hoja delante (11KM3: hoja 11) en una máquina y
# sin él en otra, para la búsqueda por trozos (tests/parciales.rs).
# --------------------------------------------------------------------------

PARCIALES = {
    "linea-4/electrico.pdf": [
        ["Disyuntor general", "Disyuntor 11QM0", "Contactor -11KM3"],
        ["Motor de la bomba", "Contactor -12KM3:A1", "Contactor -12KM30"],
        ["Maniobra", "Rele 13KA12", "Sonda 13B1"],
    ],
    # El KM3 del manual es un ejemplo, no el de la máquina
    "linea-4/variadores/manual.pdf": [
        ["Esquema tipico", "Contactor de linea KM3"],
    ],
    "torno-2/electrico.pdf": [
        ["Cuadro del torno", "Contactor -KM3"],
    ],
}


def escribir_sueltos(carpeta: str, pdfs: dict[str, list[list[str]]]) -> None:
    """PDFs de una carpeta de datos aparte (no salen en esperado.tsv)."""
    for ruta, paginas in pdfs.items():
        destino = RAIZ / carpeta / ruta
        destino.parent.mkdir(parents=True, exist_ok=True)
        destino.write_bytes(pdf([[[l] for l in p] for p in paginas]))
        print(f"{carpeta}/{ruta}: {len(paginas)} páginas")


def fixtures_lectura() -> None:
    escribir_sueltos("lectura", LECTURA)


def fixtures_carpetas() -> None:
    escribir_sueltos("carpetas", CARPETAS)


def fixtures_parciales() -> None:
    escribir_sueltos("parciales", PARCIALES)


def serializar(objetos: list[bytes]) -> bytes:
    """Escribe los objetos (el 1 es el catálogo) con su tabla xref."""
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
        # El largo pide abrir con miniaturas: el visor debe ignorarlo (pagemode=none).
        modo = "UseThumbs" if ruta.startswith("nave-norte/") else None
        tamano = A3_APAISADO if ruta in APAISADOS else A4
        destino.write_bytes(pdf(paginas, modo, tamano))
        print(f"{ruta}: {len(paginas)} páginas")

    # Sin OCR, la página escaneada no tiene texto
    carpeta, archivo = ESCANEADO.split("/", 1)
    filas.add(("-", "sin-texto", carpeta, archivo, 1))
    destino = DATOS / ESCANEADO
    destino.parent.mkdir(parents=True, exist_ok=True)
    destino.write_bytes(pdf_escaneado())
    print(f"{ESCANEADO}: 1 página escaneada")

    destino = RAIZ / CRUZADAS
    destino.parent.mkdir(parents=True, exist_ok=True)
    destino.write_bytes(pdf_cruzadas())
    print(f"{CRUZADAS}: 6 páginas con referencias cruzadas")

    fixtures_lectura()
    fixtures_carpetas()
    fixtures_parciales()

    with ESPERADO.open("w", encoding="utf-8") as f:
        f.write("# Generado por generar.py; no editar a mano\n")
        f.write("consulta\tmodo\tmaquina\tarchivo\tpagina\n")
        for fila in sorted(filas):
            f.write("\t".join(map(str, fila)) + "\n")
    print(f"{ESPERADO.name}: {len(filas)} filas")


if __name__ == "__main__":
    import sys

    # `lectura`, `carpetas` o `parciales`: solo esa carpeta de datos
    if sys.argv[1:] == ["lectura"]:
        fixtures_lectura()
    elif sys.argv[1:] == ["carpetas"]:
        fixtures_carpetas()
    elif sys.argv[1:] == ["parciales"]:
        fixtures_parciales()
    else:
        main()
