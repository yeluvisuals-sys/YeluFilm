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
- **Muziek en geluiden**: 24 eigen muziekstukken die zo lang worden als je video en 48 geluidseffecten, vrij te gebruiken, plus zoeken naar vrije muziek van anderen.
- **YouTube**: exporteren en meteen de uploadpagina openen, of rechtstreeks uploaden na een eenmalige aanmelding bij Google.
- **Kleur**: eenvoudige nodes achter elkaar, kleurwielen, curven, scopes, log naar Rec. 709 door je camera te kiezen,
  en je eigen LUT's bewaren (sleep een `.cube` in het venster of maak er een van je kleuren).
- **Tekst**: 491 lettertypefamilies en 84 tekststijlen (chroom, goud, neon, 3D, papier, glitch en meer) uit YeluStudio.
  De tekst blijft te bewerken en elke stijl kan bewegen.
- **Slim selecteren**: een persoon, de lucht of een aangeklikt voorwerp in de hele clip selecteren met één klik, zonder
  green screen. Uitknippen, achtergrond vervagen, kleuren aanpassen of de rest zwart-wit. Tekst of een sticker kan iets
  in beeld volgen. Alles gebeurt op je eigen computer.
- **Geluid**: mixer, effecten en luidheidsmeters.
- **Hulp (F1)**: stel je vraag in gewone woorden. Je krijgt de stappen te zien, met de knop of het menu waar je moet
  zijn, en een YouTube-zoekopdracht die erbij past. Met een eigen API-sleutel kan Claude ook vrije vragen beantwoorden;
  dat staat uit tot je het zelf aanzet.
- **Rustig**: het donkere, kalme thema van YeluStudio is de standaard. Andere thema's staan in Instellingen.
- **Nederlands**: de interface volgt de taal van je systeem en is te wijzigen onder Bewerken ▸ Taal.

YeluFilm is nog jong. Wat ontbreekt, staat in [docs/gaps.md](docs/gaps.md). De belangrijkste punten: een project
uit Premiere Pro (`.prproj`) open je rechtstreeks, maar ondertitels, grafische lagen en sommige effecten komen niet mee. Plug-ins werken voor beeld (OpenFX) en geluid (VST3), met schuiven in YeluFilm zelf: eigen vensters van plug-ins en plug-ins die alleen op de grafische kaart rekenen, werken nog niet. Kleurnodes staan achter elkaar; naast elkaar kan nog niet.

## Installeren op Windows

Download `YeluFilm-Setup-….exe` bij de [laatste versie](https://github.com/yeluvisuals-sys/YeluFilm/releases/latest). GitHub
publiceert een nieuwe versie zelf zodra het versienummer op `main` omhooggaat. Het bestand is niet ondertekend, dus Windows toont de eerste keer een waarschuwing.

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
