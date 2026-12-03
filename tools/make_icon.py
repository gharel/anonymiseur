"""Génère l'icône d'Anonymiseur (« document caviardé ») dans assets/logo/.

    uv run --project tools tools/make_icon.py

Sorties : icon-1024.png (paquet macOS), icon-256.png (fenêtre, site), icon.ico
(exécutable Windows, 16 à 256 px) et une copie pour le site (site/img/icon-256.png).
Dessin vectoriel simple rendu par Pillow avec suréchantillonnage ; en dessous de
48 px, une variante allégée (trois lignes plus épaisses) reste lisible.
Le logo de Skazy Formation, lui, reste dans assets/charte (copie générée de
design-skazy, à ne pas modifier).
"""

from pathlib import Path

from PIL import Image, ImageDraw

RACINE = Path(__file__).resolve().parent.parent
SORTIE = RACINE / "assets" / "logo"
SITE = RACINE / "site" / "img"

VERT = (0x50, 0x96, 0x7C, 255)
VERT_FONCE = (0x2F, 0x62, 0x50, 255)
BLANC = (255, 255, 255, 255)
GRIS_LIGNE = (0xCE, 0xD4, 0xDA, 255)
GRIS_PLI = (0xDE, 0xE2, 0xE6, 255)

# Grille de dessin : 256 unités, comme le SVG de la proposition retenue.
GRILLE = 256
SURECHANTILLON = 4
# En dessous de cette taille, la variante allégée.
SEUIL_SIMPLE = 48


def dessiner(taille: int) -> Image.Image:
    s = taille * SURECHANTILLON / GRILLE
    image = Image.new("RGBA", (round(GRILLE * s),) * 2, (0, 0, 0, 0))
    d = ImageDraw.Draw(image)

    def r(x0, y0, x1, y1, rayon, couleur):
        d.rounded_rectangle((x0 * s, y0 * s, x1 * s, y1 * s), radius=rayon * s, fill=couleur)

    def poly(points, couleur):
        d.polygon([(x * s, y * s) for x, y in points], fill=couleur)

    r(0, 0, GRILLE, GRILLE, 56, VERT)
    # Page, coin supérieur droit replié.
    r(62, 44, 192, 212, 14, BLANC)
    poly([(150, 42), (194, 42), (194, 86)], VERT)
    poly([(152, 44), (152, 70), (156, 80), (166, 84), (192, 84)], GRIS_PLI)

    if taille < SEUIL_SIMPLE:
        r(82, 100, 172, 120, 10, GRIS_LIGNE)
        r(82, 132, 172, 160, 14, VERT_FONCE)
        r(82, 172, 150, 192, 10, GRIS_LIGNE)
    else:
        r(84, 104, 172, 116, 6, GRIS_LIGNE)
        r(84, 128, 172, 148, 10, VERT_FONCE)
        r(84, 160, 124, 172, 6, GRIS_LIGNE)
        r(132, 158, 172, 174, 8, VERT_FONCE)
        r(84, 184, 148, 196, 6, GRIS_LIGNE)

    return image.resize((taille, taille), Image.LANCZOS)


def main() -> None:
    SORTIE.mkdir(parents=True, exist_ok=True)
    dessiner(1024).save(SORTIE / "icon-1024.png", optimize=True)
    i256 = dessiner(256)
    i256.save(SORTIE / "icon-256.png", optimize=True)
    i256.save(SITE / "icon-256.png", optimize=True)
    tailles = [16, 24, 32, 48, 64, 128, 256]
    images = [dessiner(t) for t in tailles]
    images[-1].save(
        SORTIE / "icon.ico",
        format="ICO",
        sizes=[(t, t) for t in tailles],
        append_images=images[:-1],
    )
    print("icônes écrites dans", SORTIE)


if __name__ == "__main__":
    main()
