"""Genera el ícono de OPC: assets/logo.png (512 px) y assets/chat-opc.ico.

Es el ícono de la guía de marca "OPC · Marca y diseño": una placa celeste con
el símbolo en tinta. El símbolo es la O de OPC hecha globo de chat: un aro
(radio 18, grosor 10, en una grilla de 48) con el cuarto de abajo a la
izquierda cuadrado en punta. Se dibuja a 8x y se reduce para que los bordes
queden suaves.

Uso:  python -I assets/generar-logo.py [carpeta de salida]
"""

import sys
from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent
CELESTE = "#5CB8FF"   # celeste
TINTA = "#06223A"     # sobre-celeste

PLACA_RADIO = 11      # esquinas de la placa, sobre 48
ESCALA = 0.62         # el símbolo ocupa el 62 % de la placa
DX, DY = 24 - 24 * ESCALA + 0.6, 24 - 24 * ESCALA - 0.6  # corrección óptica: la punta pesa abajo a la izquierda


def icon(side: int) -> Image.Image:
    S = side * 8
    u = S / 48
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(img).rounded_rectangle([0, 0, S - 1, S - 1], radius=PLACA_RADIO * u, fill=CELESTE)

    def p(x, y):
        return ((DX + x * ESCALA) * u, (DY + y * ESCALA) * u)

    mask = Image.new("L", (S, S), 0)
    d = ImageDraw.Draw(mask)
    cx, cy = p(24, 24)
    R = 18 * ESCALA * u
    d.ellipse([cx - R, cy - R, cx + R, cy + R], fill=255)
    # Cuarto inferior izquierdo en punta (con la punta apenas redondeada).
    x0, y0 = p(6, 24)
    x1, y1 = p(24, 42)
    tip = 2.5 * ESCALA * u
    d.rounded_rectangle([x0, y0, x1, y1], radius=tip, fill=255)
    d.rectangle([x0 + tip, y0, x1, y1], fill=255)
    d.rectangle([x0, y0, x1, y1 - tip], fill=255)
    r = 8 * ESCALA * u
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=0)
    img.paste(Image.new("RGBA", (S, S), TINTA), (0, 0), mask)
    return img.resize((side, side), Image.LANCZOS)


icon(512).save(OUT / "logo.png")
icon(256).save(OUT / "chat-opc.ico", sizes=[(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
print("listo:", OUT / "logo.png", OUT / "chat-opc.ico")
