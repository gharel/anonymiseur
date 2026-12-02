#!/usr/bin/env python3
"""Prépare la liste des prénoms du Pacifique (crates/anon-dict/data/prenoms_pacifique.txt).

Usage : uv run --project tools python tools/prepare_pacifique.py [--refresh]

Bibliothèque standard uniquement. Comme `prepare_dicts.py`, le script télécharge
sa source (l'application, elle, n'utilise jamais le réseau) ; le fichier produit
est versionné.

Source : liste annuelle des prénoms des nouveau-nés déclarés à l'état civil de
Pirae (Polynésie française), commune du centre hospitalier de la Polynésie
française : environ 2 000 naissances par an, bien au-delà de la commune. Une
liste de prénoms et de leurs effectifs, sans nom de famille ni personne. Licence
Ouverte (Etalab).

Sortie : `forme_pliée<TAB>palier`, triée, seulement les prénoms absents de
`prenoms.txt` (fichier de l'Insee), des mots courants et des communes ; plus la
section « prenoms_pacifique.txt » de SOURCES.md (entre ses deux marqueurs).

Aucune liste de noms de famille du Pacifique publiée sous une licence ouverte
n'a été trouvée (data.gouv.nc, data.gouv.fr, ISEE, ISPF, STSEE) : les noms
kanak, wallisiens, futuniens et polynésiens sont repérés par une règle
d'orthographe du détecteur (crates/anon-dict/src/detector.rs), pas par une liste.
"""

from __future__ import annotations

import csv
import datetime
import io
import sys
from collections import Counter

from prepare_dicts import DATA, POPULATION_MARKER, clean_entry, decode, download

DATASET_PAGE = (
    "https://www.data.gouv.fr/datasets/"
    "liste-annuelle-des-prenoms-des-nouveaux-nes-declares-a-letat-civil-de-pirae"
)
CSV_URL = (
    "https://static.data.gouv.fr/resources/"
    "liste-annuelle-des-prenoms-des-nouveaux-nes-declares-a-letat-civil-de-pirae/"
    "20190331-004822/liste-annuelle-des-prenoms.csv"
)

# --- Seuils (nombres magiques nommés) --------------------------------------

# Naissances cumulées (toutes années) pour qu'un prénom soit retenu : écarte les
# prénoms portés par un ou deux enfants seulement.
MIN_BIRTHS = 3
# Paliers : un prénom du Pacifique n'est jamais « très courant » à l'échelle des
# listes de l'Insee ; palier 2 (courant) à partir de ce nombre de naissances,
# palier 1 (rare) sinon. Le détecteur ne retient un prénom isolé qu'au palier 2.
TIER2_BIRTHS = 20

OUTPUT = "prenoms_pacifique.txt"
# Section de SOURCES.md écrite par ce script : entre ce marqueur et celui de
# tools/prepare_population.py (conservés par les deux autres scripts).
MARKER = "<!-- prepare_pacifique.py -->"


def known(name: str) -> set[str]:
    """Formes pliées d'une liste de `data/` (première colonne)."""
    path = DATA / name
    return {line.split("\t", 1)[0] for line in path.read_text(encoding="utf-8").splitlines() if line}


def build(refresh: bool) -> tuple[dict[str, int], dict[str, int]]:
    text = decode(download(CSV_URL, refresh))
    reader = csv.DictReader(io.StringIO(text))
    totals: Counter[str] = Counter()
    years: set[str] = set()
    for row in reader:
        name = (row.get("ENFANT_PRENOM") or "").strip()
        count = (row.get("NOMBRE_OCCURRENCES") or "").strip()
        if not name or not count.isdigit():
            continue
        f = clean_entry(name)
        if f:
            totals[f] += int(count)
            years.add((row.get("ANNEE") or "").strip())
    if not totals:
        raise SystemExit("fichier de Pirae vide ou format inattendu")
    insee = known("prenoms.txt")
    words = known("mots_courants.txt")
    communes = known("communes.txt")
    kept = {
        f: (2 if n >= TIER2_BIRTHS else 1)
        for f, n in totals.items()
        if n >= MIN_BIRTHS and f not in insee and f not in words and f not in communes
    }
    stats = {
        "lus": len(totals),
        "naissances": sum(totals.values()),
        "retenus": len(kept),
        "palier2": sum(1 for t in kept.values() if t == 2),
        "deja_insee": sum(1 for f, n in totals.items() if n >= MIN_BIRTHS and f in insee),
        "annee_min": int(min(y for y in years if y.isdigit())),
        "annee_max": int(max(y for y in years if y.isdigit())),
    }
    return kept, stats


def write_list(entries: dict[str, int]) -> None:
    path = DATA / OUTPUT
    lines = [f"{k}\t{v}" for k, v in sorted(entries.items(), key=lambda kv: kv[0].encode())]
    path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(f"{OUTPUT}: {len(entries)} entrées, {path.stat().st_size} octets")


def write_sources(today: str, stats: dict[str, int]) -> None:
    section = f"""{MARKER}
## prenoms_pacifique.txt

Généré par `tools/prepare_pacifique.py` le {today}. Ne pas éditer à la main.

- Source : Ville de Pirae (Polynésie française), « Liste annuelle des prénoms des nouveaux-nés
  déclarés à l'état-civil de Pirae » (modèle SCDL « Prénoms des nouveaux-nés »), naissances
  {stats['annee_min']} à {stats['annee_max']} ({stats['naissances']} naissances). Pirae est la commune du centre
  hospitalier de la Polynésie française : la liste dépasse largement la commune et couvre
  les prénoms polynésiens courants.
- Page : {DATASET_PAGE}
- Fichier utilisé : {CSV_URL}
- Licence : Licence Ouverte / Open Licence (Etalab), compatible AGPL-3.0.
- Contenu : des prénoms et leurs effectifs par année, jamais de nom de famille ni de personne.
- Traitement : effectifs cumulés toutes années, prénoms d'au moins {MIN_BIRTHS} naissances
  ({stats['lus']} prénoms lus) ; écartés ceux déjà dans `prenoms.txt` ({stats['deja_insee']}),
  les mots courants et les communes. Restent {stats['retenus']} prénoms. Palier 2 si au moins
  {TIER2_BIRTHS} naissances ({stats['palier2']} prénoms), 1 sinon : un prénom isolé n'est repéré
  qu'au palier 2.
- Noms de famille du Pacifique : aucune liste publiée sous licence ouverte n'a été trouvée
  (recherche de décembre 2026 : data.gouv.nc, data.gouv.fr, publications de l'ISEE, de l'ISPF
  et du STSEE).
  Les noms kanak, wallisiens, futuniens et polynésiens qui suivent un prénom connu (seul ou
  derrière une civilité) sont repérés par une règle d'orthographe du détecteur, et proposés
  « à décider ».

"""
    path = DATA / "SOURCES.md"
    old = path.read_text(encoding="utf-8")
    start = old.find(MARKER)
    end = old.find(POPULATION_MARKER)
    if end < 0:
        raise SystemExit(f"marqueur {POPULATION_MARKER} absent de SOURCES.md")
    head = old[: start if 0 <= start < end else end].rstrip("\n") + "\n\n"
    path.write_text(head + section + old[end:], encoding="utf-8", newline="\n")


def main() -> None:
    refresh = "--refresh" in sys.argv[1:]
    entries, stats = build(refresh)
    write_list(entries)
    write_sources(datetime.date.today().isoformat(), stats)
    print(stats)


if __name__ == "__main__":
    main()
