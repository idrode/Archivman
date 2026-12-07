#!/usr/bin/env python3
"""Genera los PDFs de prueba INVENTADOS de tests/fixtures/data.

Solo usa la librería estándar. Uso: python3 tests/fixtures/generar.py
Cada página es una lista de líneas; una lista vacía es una página sin texto
(simula un escaneo).
"""

from pathlib import Path

BASE = Path(__file__).resolve().parent / "data"

PDFS = {
    "prensa-15/electrico.pdf": [
        [
            "PRENSA 15 - ESQUEMA ELECTRICO",
            "Hoja 1: Alimentación general",
            "Interruptor general Q1.2  400 V  32 A",
            "Contactor de línea -KM3 (bobina 24 V DC)",
        ],
        [
            "Hoja 2: Mando",
            "Pulsador de emergencia -S1 en serie con relé de seguridad -K15",
            "La bobina de -KM3 se alimenta desde el borne X1:15",
        ],
        [
            "Hoja 3: Motor bomba hidráulica",
            "Motor -M1  7,5 kW, guardamotor -Q2",
            "Ver esquema hidráulico, electroválvula Y12",
        ],
    ],
    "prensa-15/hidraulico.pdf": [
        [
            "PRENSA 15 - ESQUEMA HIDRAULICO",
            "Grupo de presión: bomba de engranajes 15 l/min",
            "Válvula de presión máxima 180 bar",
        ],
        [
            "Electroválvula Y12: bajada rápida del cilindro",
            "Électrovanne Y12 (référence fabricant)",
            "Presostato -B4 ajustado a 150 bar",
        ],
    ],
    "presse-07/schema.pdf": [
        [
            "PRESSE 07 - SCHÉMA ÉLECTRIQUE",
            "Sectionneur général Q1.2",
            "Contacteur de ligne -KM3, électrovanne de sécurité Y12",
        ],
        [],  # página escaneada (sin texto)
        [
            "Défaut fréquent : pressostat -B4 déréglé",
            "Vérifier le câblage du relais -K15",
        ],
    ],
}


def escapar(texto: str) -> bytes:
    datos = texto.encode("cp1252")
    return datos.replace(b"\\", b"\\\\").replace(b"(", b"\\(").replace(b")", b"\\)")


def contenido(lineas: list[str]) -> bytes:
    if not lineas:
        return b""
    partes = [b"BT /F1 12 Tf 16 TL 50 780 Td"]
    for linea in lineas:
        partes.append(b"(" + escapar(linea) + b") Tj T*")
    partes.append(b"ET")
    return b"\n".join(partes)


def pdf(paginas: list[list[str]]) -> bytes:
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
    for ruta, paginas in PDFS.items():
        destino = BASE / ruta
        destino.parent.mkdir(parents=True, exist_ok=True)
        destino.write_bytes(pdf(paginas))
        print(f"{destino.relative_to(BASE)}: {len(paginas)} páginas")


if __name__ == "__main__":
    main()
