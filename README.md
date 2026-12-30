<p align="center">
  <img src="assets/app-icon/yelufilm.svg" width="112" height="112" alt="Het Yf-logo van YeluFilm">
</p>

<h1 align="center">YeluFilm</h1>

<p align="center">Rustig video's monteren, kleuren en geluid afwerken, in één programma.</p>

YeluFilm is een videobewerker voor Windows (en Linux en macOS), geschreven in Rust. Het hoort bij YeluStudio qua
stijl, maar is een eigen programma met een eigen repository.

## Wat het kan

- **Pagina's onderaan**: Importeren, Assemblage, Montage, Effecten, Kleur, Audio en Exporteren.
- **Montage**: bron- en programmamonitor, meerdere sporen, alle trimgereedschappen, multicam, titels en ondertitels.
- **Kleur**: kleurwielen, curven, scopes en LUT's.
- **Geluid**: mixer, effecten en luidheidsmeters.
- **Hulp (F1)**: stel je vraag in gewone woorden. Je krijgt de stappen te zien, met de knop of het menu waar je moet
  zijn, en een YouTube-zoekopdracht die erbij past. Met een eigen API-sleutel kan Claude ook vrije vragen beantwoorden;
  dat staat uit tot je het zelf aanzet.
- **Rustig**: het donkere, kalme thema van YeluStudio is de standaard. Andere thema's staan in Instellingen.
- **Nederlands**: de interface volgt de taal van je systeem en is te wijzigen onder Bewerken ▸ Taal.

YeluFilm is nog jong. Wat ontbreekt, staat in [docs/gaps.md](docs/gaps.md). De belangrijkste punten: projecten uit
Premiere Pro openen lukt via FCP7 XML, AAF of OTIO en niet rechtstreeks, plug-ins (VST3, OpenFX) werken nog niet, en
kleur werkt met lagen effecten en niet met een schema van nodes.

## Installeren op Windows

Elke bouw op GitHub maakt een installatiebestand: open **Actions ▸ Windows-installatie**, kies de laatste run en
download **YeluFilm-Windows**. Het bestand is niet ondertekend, dus Windows toont de eerste keer een waarschuwing.

## Zelf bouwen

```sh
cargo run --release -p filmcraft              # het programma
cargo run --release -p filmcraft -- --demo    # met het demoproject
cargo run -p filmcraft -- --control 9886      # met de besturingspoort, zie docs/control-protocol.md
```

Op Linux zijn eerst `libasound2-dev`, `libxkbcommon-dev` en `libwayland-dev` nodig. De crates heten intern nog
`filmcraft-*`, zodat verbeteringen uit FilmCraft makkelijk over te nemen zijn. Regels voor wijzigingen staan in
[AGENTS.md](AGENTS.md), de opbouw in [docs/architecture.md](docs/architecture.md).

## Herkomst en licentie

YeluFilm is gebaseerd op [FilmCraft](https://github.com/storytold/filmcraft) van het ArtCraft-team, commit
`7026b8b9ef2dae98523f49e730953d0cd5136f56`. YeluFilm is geen product van ArtCraft en wordt er niet door ondersteund.

De code valt onder [MIT](LICENSE-MIT) of [Apache-2.0](LICENSE-APACHE), naar keuze. Vermeldingen staan in
[NOTICE](NOTICE), en de maker en licentie van elk lettertype, pictogram en ander bestand in
[ATTRIBUTION.md](ATTRIBUTION.md). De naam YeluFilm en het Yf-logo vallen niet onder die licentie.
