"""Recorta as capturas do guia, marca os números e embute as imagens no HTML."""
import base64, glob, pathlib, re, sys
from PIL import Image, ImageDraw, ImageFont

trab, guia, saida = map(pathlib.Path, sys.argv[1:4])
# captura: (figura, recorte, [(número, x, y)]) nos pixels da captura de 1600x900
FIGURAS = {
    "guia_1_vazio": ("1_vazio", (0, 0, 1600, 900), [(1, 34, 84), (2, 196, 99), (3, 735, 470), (4, 1440, 121)]),
    "guia_2_nome": ("2_nome", (0, 0, 1600, 520), [(1, 256, 202), (2, 1336, 251)]),
    "guia_4_ligados": ("3_ligados", (290, 330, 1180, 510), [(1, 427, 482), (2, 525, 482)]),
    "guia_5_tempos": ("4_tempos", (890, 230, 1600, 600), [(1, 1336, 400), (2, 1336, 472)]),
    "guia_6_modelo": ("5_modelo", (0, 0, 1600, 540), [(1, 1336, 199), (2, 1336, 413), (3, 147, 84), (4, 942, 84)]),
    "guia_7_rodando": ("6_rodando", (0, 80, 1200, 660), [(1, 252, 121), (2, 252, 157)]),
    "guia_8_gargalo": ("7_gargalo", (290, 34, 1600, 590), [(1, 1044, 54), (2, 462, 498)]),
    "guia_9_cenarios": ("8_cenarios", (290, 90, 1600, 460), [(1, 555, 130), (2, 800, 260), (3, 520, 346), (4, 1040, 346)]),
    "guia_10_relatorio": ("9_relatorio", (290, 90, 1600, 730), [(1, 730, 130), (2, 748, 558), (3, 361, 610), (4, 304, 663)]),
}
fonte = ImageFont.truetype("segoeuib.ttf", 17)
for captura, (figura, recorte, marcas) in FIGURAS.items():
    im = Image.open(trab / f"{captura}.png").convert("RGB")
    d = ImageDraw.Draw(im)
    for n, x, y in marcas:
        d.ellipse((x - 13, y - 13, x + 13, y + 13), fill="#ff8a1f", outline="#000000")
        d.text((x, y), str(n), fill="#000000", font=fonte, anchor="mm")
    im.crop(recorte).save(guia / "imagens" / f"{figura}.png", optimize=True)
im = Image.open(glob.glob(str(trab / "resumo-*.png"))[0]).convert("RGB")
im.crop((0, 0, im.width, int(im.height * 0.45))).save(guia / "imagens" / "10_resumo.png", optimize=True)

html = (guia / "guia.html").read_text(encoding="utf-8")
html = re.sub(
    r'src="(imagens/[^"]+)"',
    lambda m: 'src="data:image/png;base64,' + base64.b64encode((guia / m[1]).read_bytes()).decode() + '"',
    html,
)
saida.write_text(html, encoding="utf-8", newline="\n")
