//! What the library holds. Names and groups are English; the interface translates them.

/// How a piece of music is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Piano,
    Ambient,
    Lofi,
    Acoustic,
    Dance,
    Trap,
    Cinematic,
    Retro,
    Inspiring,
}

/// What a piece of music is made from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tune {
    pub(crate) style: Style,
    pub(crate) bpm: f32,
    /// The home note as a MIDI number near the middle of the keyboard.
    pub(crate) key: i32,
    pub(crate) minor: bool,
    /// One chord a bar, as steps of the scale.
    pub(crate) chords: &'static [i32],
    pub(crate) seed: u32,
}

/// Music or a sound effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Music,
    Effect,
}

/// One sound of the library.
#[derive(Clone, Copy, Debug)]
pub struct Sound {
    pub id: &'static str,
    pub name: &'static str,
    /// The mood of music, the use of an effect.
    pub group: &'static str,
    /// Other words to find it by, English and Dutch.
    pub words: &'static str,
    pub(crate) tune: Option<Tune>,
}

impl Sound {
    pub fn kind(&self) -> Kind {
        if self.tune.is_some() { Kind::Music } else { Kind::Effect }
    }
    /// Beats a minute, of music.
    pub fn bpm(&self) -> Option<f32> {
        self.tune.map(|tune| tune.bpm)
    }
}

const fn music(id: &'static str, name: &'static str, group: &'static str, words: &'static str, tune: Tune) -> Sound {
    Sound { id, name, group, words, tune: Some(tune) }
}

const fn effect(id: &'static str, name: &'static str, group: &'static str, words: &'static str) -> Sound {
    Sound { id, name, group, words, tune: None }
}

const fn tune(style: Style, bpm: f32, (key, minor): (i32, bool), chords: &'static [i32], seed: u32) -> Tune {
    Tune { style, bpm, key, minor, chords, seed }
}

/// The groups in the order they are shown.
pub const GROUPS: [&str; 11] = ["Calm", "Happy", "Energetic", "Exciting", "Cool", "Moving", "Transitions", "Hits", "Screen and text", "Nature and mood", "Fun"];

/// Every sound, music first.
pub const SOUNDS: &[Sound] = &[
    music("morning-light", "Morning Light", "Calm", "piano soft zacht rustig ochtend", tune(Style::Piano, 72.0, (60, false), &[0, 4, 5, 3], 3)),
    music(
        "still-water",
        "Still Water",
        "Calm",
        "ambient relax yoga meditation meditatie natuur",
        tune(Style::Ambient, 60.0, (57, false), &[0, 0, 3, 3, 5, 5, 3, 3], 8),
    ),
    music("night-sky", "Night Sky", "Calm", "ambient space ruimte nacht sterren", tune(Style::Ambient, 56.0, (62, true), &[0, 0, 5, 5, 2, 2, 6, 6], 21)),
    music("rainy-window", "Rainy Window", "Calm", "lofi chill study studeren koffie regen", tune(Style::Lofi, 76.0, (60, false), &[3, 2, 1, 0], 5)),
    music("late-coffee", "Late Coffee", "Calm", "lofi jazz chill avond koffie", tune(Style::Lofi, 82.0, (65, false), &[1, 4, 0, 5], 14)),
    music("sunny-walk", "Sunny Walk", "Happy", "guitar gitaar acoustic vlog zomer wandelen", tune(Style::Acoustic, 104.0, (62, false), &[0, 3, 4, 3], 6)),
    music("road-trip", "Road Trip", "Happy", "guitar gitaar travel reis vakantie vlog", tune(Style::Acoustic, 116.0, (67, false), &[0, 4, 5, 3], 19)),
    music("weekend", "Weekend", "Happy", "guitar gitaar family familie kinderen", tune(Style::Acoustic, 96.0, (60, false), &[0, 5, 3, 4], 27)),
    music("good-news", "Good News", "Happy", "positive positief bedrijf corporate uitleg", tune(Style::Inspiring, 112.0, (60, false), &[0, 3, 5, 4], 9)),
    music("summer-party", "Summer Party", "Energetic", "house dance feest zomer club", tune(Style::Dance, 122.0, (57, true), &[0, 5, 2, 6], 4)),
    music("full-speed", "Full Speed", "Energetic", "house dance sport fitness snel", tune(Style::Dance, 128.0, (62, true), &[5, 6, 0, 0], 12)),
    music("bright-lights", "Bright Lights", "Energetic", "house pop dance festival", tune(Style::Dance, 124.0, (60, false), &[5, 3, 0, 4], 33)),
    music("night-drive", "Night Drive", "Energetic", "synthwave retro eighties jaren 80 auto", tune(Style::Retro, 100.0, (57, true), &[0, 5, 2, 6], 7)),
    music("arcade", "Arcade", "Energetic", "synthwave retro game gaming spel", tune(Style::Retro, 112.0, (64, true), &[0, 6, 5, 6], 25)),
    music("the-chase", "The Chase", "Exciting", "action actie film spanning strings", tune(Style::Cinematic, 120.0, (62, true), &[0, 0, 5, 6], 10)),
    music("rising-storm", "Rising Storm", "Exciting", "epic episch trailer film storm", tune(Style::Cinematic, 96.0, (57, true), &[0, 5, 3, 4], 16)),
    music("heroes", "Heroes", "Exciting", "epic episch trailer overwinning sport", tune(Style::Cinematic, 108.0, (60, false), &[5, 3, 0, 4], 30)),
    music("city-nights", "City Nights", "Cool", "trap hiphop beat stad straat", tune(Style::Trap, 140.0, (57, true), &[0, 0, 5, 4], 2)),
    music("gold-chain", "Gold Chain", "Cool", "trap hiphop beat rap", tune(Style::Trap, 146.0, (61, true), &[0, 5, 0, 6], 18)),
    music("slow-motion", "Slow Motion", "Cool", "trap hiphop beat mode fashion", tune(Style::Trap, 130.0, (64, true), &[0, 3, 5, 6], 29)),
    music("old-letters", "Old Letters", "Moving", "piano sad droevig verdriet emotie", tune(Style::Piano, 66.0, (57, true), &[0, 5, 2, 6], 11)),
    music("first-dance", "First Dance", "Moving", "piano wedding trouw huwelijk liefde romantic", tune(Style::Piano, 78.0, (65, false), &[0, 4, 5, 3], 20)),
    music("we-made-it", "We Made It", "Moving", "inspiring motivatie succes bedrijf", tune(Style::Inspiring, 100.0, (62, false), &[5, 3, 0, 4], 13)),
    music("new-beginning", "New Beginning", "Moving", "inspiring hoop start documentaire", tune(Style::Inspiring, 92.0, (65, false), &[0, 4, 5, 3], 24)),
    effect("whoosh-fast", "Fast Whoosh", "Transitions", "swoosh zoef woesj snel"),
    effect("whoosh-soft", "Soft Whoosh", "Transitions", "swoosh zoef woesj zacht"),
    effect("whoosh-deep", "Deep Whoosh", "Transitions", "swoosh zoef woesj laag"),
    effect("whoosh-long", "Long Whoosh", "Transitions", "swoosh zoef woesj lang"),
    effect("swish", "Swish", "Transitions", "swoosh zoef kort tekst"),
    effect("riser-short", "Short Riser", "Transitions", "opbouw spanning tension"),
    effect("riser-long", "Long Riser", "Transitions", "opbouw spanning tension"),
    effect("fall", "Falling Tone", "Transitions", "downer vallen omlaag"),
    effect("reverse", "Reverse Cymbal", "Transitions", "omgekeerd bekken"),
    effect("impact", "Impact", "Hits", "klap inslag hit dreun"),
    effect("impact-metal", "Metal Impact", "Hits", "klap metaal inslag"),
    effect("boom", "Deep Boom", "Hits", "dreun bas explosie"),
    effect("brass", "Trailer Brass", "Hits", "braam film trailer koper"),
    effect("drum-hit", "Drum Hit", "Hits", "trommel snare slag"),
    effect("drum-roll", "Drum Roll", "Hits", "tromgeroffel spanning winnaar"),
    effect("heartbeat", "Heartbeat", "Hits", "hartslag hart spanning"),
    effect("click", "Click", "Screen and text", "klik knop button"),
    effect("mouse", "Mouse Click", "Screen and text", "muis klik computer"),
    effect("typing", "Typing", "Screen and text", "toetsenbord keyboard typen tekst"),
    effect("pop", "Pop", "Screen and text", "plop tekst sticker"),
    effect("bubble", "Bubbles", "Screen and text", "bellen plop water"),
    effect("ding", "Ding", "Screen and text", "bel bell tip"),
    effect("message", "Message", "Screen and text", "bericht melding notification"),
    effect("success", "Success", "Screen and text", "gelukt juist correct goed"),
    effect("wrong", "Wrong", "Screen and text", "fout error buzzer"),
    effect("coin", "Coin", "Screen and text", "munt geld game money"),
    effect("camera", "Camera", "Screen and text", "foto sluiter shutter flits"),
    effect("glitch", "Glitch", "Screen and text", "storing digitaal"),
    effect("glitch-long", "Long Glitch", "Screen and text", "storing digitaal"),
    effect("static", "TV Static", "Screen and text", "ruis televisie sneeuw"),
    effect("censor", "Censor Beep", "Screen and text", "piep bleep vloeken"),
    effect("countdown", "Countdown", "Screen and text", "aftellen start race"),
    effect("tape-stop", "Tape Stop", "Screen and text", "stoppen band pauze"),
    effect("rain", "Rain", "Nature and mood", "regen weer"),
    effect("wind", "Wind", "Nature and mood", "waaien weer storm"),
    effect("sea", "Sea", "Nature and mood", "zee golven strand waves"),
    effect("fire", "Campfire", "Nature and mood", "vuur kampvuur haard"),
    effect("thunder", "Thunder", "Nature and mood", "donder onweer bliksem"),
    effect("night", "Crickets", "Nature and mood", "krekels nacht zomer"),
    effect("vinyl", "Old Record", "Nature and mood", "plaat vinyl gekraak retro"),
    effect("boing", "Boing", "Fun", "veer cartoon springen"),
    effect("slide-up", "Slide Whistle Up", "Fun", "fluit cartoon omhoog"),
    effect("slide-down", "Slide Whistle Down", "Fun", "fluit cartoon omlaag vallen"),
    effect("laser", "Laser", "Fun", "schieten game ruimte"),
    effect("clock", "Clock", "Fun", "klok tikken tijd"),
    effect("alarm", "Alarm Clock", "Fun", "wekker wakker"),
    effect("phone", "Buzzing Phone", "Fun", "telefoon trillen gsm"),
    effect("applause", "Applause", "Fun", "applaus klappen publiek"),
];

/// The sound with this id.
pub fn find(id: &str) -> Option<&'static Sound> {
    SOUNDS.iter().find(|sound| sound.id == id)
}
