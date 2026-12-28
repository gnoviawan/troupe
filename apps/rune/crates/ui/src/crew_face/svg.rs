//! The Faces V2 generator, ported from the approved design's `portraitFace`. A whole face is
//! the same SVG text the design draws (golden-tested against it); the layers split it so Rune
//! can move the eyes, blink and react without drawing a new SVG per frame.

use model::crew_face::{Face, FaceState, SPECIES, TONES};

/// Each tone's fur, dark accent and light accent (`colors` in the design).
pub const PALETTE: [[&str; 3]; 8] = [
    ["#83baff", "#377ed8", "#cce6ff"],
    ["#ffb18a", "#e27556", "#ffe0c6"],
    ["#ffc359", "#db7b27", "#ffe49b"],
    ["#f6a3bd", "#cf6086", "#ffdae2"],
    ["#b5a6fc", "#7c66d3", "#e2dbff"],
    ["#75d6bf", "#309e90", "#c2f4dc"],
    ["#e6eaee", "#758699", "#ffffff"],
    ["#91a3bd", "#4d5d76", "#cfd8eb"],
];

const BLACK: &str = "#10141d";
const MILK: &str = "#fffbf0";
const DARK: &str = "#232a39";
const MIRROR: &str = r#"<g transform="translate(240 0) scale(-1 1)">"#;

/// How large the face draws. Mini (32 pt or less) drops the eye lights and cheeks and zooms in;
/// Preview leaves room around the face for the hop and the hearts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    Mini,
    Normal,
    Preview,
}

impl Size {
    /// The SVG viewBox `[x, y, w, h]` for a face wearing `gear`.
    #[must_use]
    pub fn view_box(self, gear: u8) -> [f32; 4] {
        match self {
            Size::Preview => [-20.0, -22.0, 280.0, 274.0],
            _ if gear == 1 => [-6.0, -9.0, 252.0, 252.0],
            Size::Mini => [5.0, 0.0, 230.0, 230.0],
            Size::Normal => [0.0, -6.0, 240.0, 240.0],
        }
    }
}

/// Which part of the face an SVG draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    /// The face as the design draws it.
    Whole,
    /// Everything but the eyes, plus the Done sparkles above mini size.
    Body,
    /// Only the eyes, so they can look around over the body.
    Eyes,
    /// The whole face with its eyes shut, shown for a blink.
    Shut,
    /// The whole face reacting to a tap: happy eyes and an open smile.
    Loved,
    /// The hearts that float up from a tap.
    Hearts,
    /// The head and the ears with a black edge this many SVG units wide, half of it outside them.
    /// It goes under the face, so that only the outer half shows.
    Edge(u16),
}

fn path(d: &str, c: &str) -> String {
    format!(r#"<path d="{d}" fill="{c}"/>"#)
}

fn stroke(d: &str, c: &str, w: f32) -> String {
    format!(
        r#"<path d="{d}" stroke="{c}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
    )
}

fn oval(x: f32, y: f32, r: f32, h: f32, c: &str) -> String {
    format!(r#"<ellipse cx="{x}" cy="{y}" rx="{r}" ry="{h}" fill="{c}"/>"#)
}

fn both(el: &str) -> String {
    format!("{el}{MIRROR}{el}</g>")
}

const BASE: [&str; 6] = [
    "M19 139Q22 75 89 59Q120 52 151 59Q218 75 221 139Q228 204 120 204Q12 204 19 139Z",
    "M31 146C31 96 69 70 120 70S209 96 209 146Q209 210 120 210T31 146Z",
    "M18 139C18 86 55 43 120 43S222 86 222 139Q222 207 120 207T18 139Z",
    "M23 128Q23 83 87 64Q120 54 153 64Q217 83 217 128Q245 204 120 204Q-5 204 23 128Z",
    "M24 98Q33 62 74 52Q120 37 166 52Q207 62 216 98C239 168 183 204 120 204S1 168 24 98Z",
    "M27 137C27 71 63 31 120 31S213 71 213 137Q213 208 120 208T27 137Z",
];
const HEART: &str =
    "M120 111C95 62 42 85 42 141Q42 212 120 216Q198 212 198 141C198 85 145 62 120 111Z";
const NOSE: &str = "M110 147C108 140 132 140 130 147Q127 155 120 155Q113 155 110 147";
const BEAK: &str = "M108 151Q120 142 132 151Q134 154 123 164Q120 167 117 164Q106 154 108 151";

/// The parts `portraitFace` builds, before they are put together.
struct Parts {
    /// The head and the ears alone, nothing drawn on them.
    shape: String,
    head: String,
    band: String,
    cheeks: String,
    eyes: String,
    shut: String,
    nose: String,
    mouth: String,
    affection: String,
    accessory: String,
    charm: bool,
    fx: String,
    hearts: String,
}

fn parts(face: Face, state: FaceState, mini: bool) -> Parts {
    let k = usize::from(face.kind);
    let [a, b, t] = PALETTE[usize::from(face.tone)];
    let (cat, bunny, panda, dog, owl, bird) = (k == 0, k == 1, k == 2, k == 3, k == 4, k >= 4);
    let base = BASE[k];
    let ear = if cat {
        path("M21 117L26 49Q28 21 51 35L92 61L72 106Z", a)
            + &path("M39 88L41 58Q41 49 50 55L72 69Q51 76 39 88", b)
    } else if dog {
        path("M23 130L15 54Q13 17 42 31Q68 41 87 64L66 104Z", a)
            + &path("M39 100L31 54Q29 43 41 51L71 76Q51 82 39 100", b)
    } else if bunny {
        path("M67 102C27 -9 94 -28 107 84Z", a) + &path("M79 87C52 4 88 8 94 82Z", t)
    } else if panda {
        oval(50.0, 72.0, 37.0, 37.0, DARK)
    } else if owl {
        path("M24 98L17 50Q14 31 33 37L74 52L69 91Z", a)
    } else {
        String::new()
    };
    let left = format!(r#"<g class="twitch">{ear}</g>"#);
    let ears =
        format!(r#"{left}<g class="rightEar" transform="translate(240 0) scale(-1 1)">{left}</g>"#);
    let shape = format!("{ears}{}", path(base, a));
    let mut head = if panda || bunny {
        format!("{ears}{}", path(base, a))
    } else {
        format!("{}{ears}", path(base, a))
    };
    let patches = match k {
        0 => path(
            "M52 208Q49 164 83 159C105 156 102 139 120 139S135 156 157 159Q191 164 188 208Z",
            MILK,
        ),
        1 => String::new(),
        2 => both(&format!(
            r#"<ellipse cx="76" cy="129" rx="33" ry="38" transform="rotate(32 76 129)" fill="{DARK}"/>"#
        )),
        3 => {
            path(
                "M39 180Q38 146 73 153C111 162 95 113 120 88C145 113 129 162 167 153Q202 146 201 180L189 213H51Z",
                MILK,
            ) + &both(&oval(75.0, 100.0, 12.0, 6.0, MILK))
        }
        4 => {
            both(&oval(79.0, 127.0, 45.0, 46.0, MILK))
                + &path("M77 130L120 116L163 130L120 174Z", MILK)
        }
        _ => path(HEART, MILK),
    };
    let markings = match face.mark {
        1 => format!(
            r#"<g transform="translate(121 {}) skewX(-13)">{}</g>"#,
            [62, 77, 51, 63, 52, 40][k],
            path(
                "M-16 0Q-16 -4 -12 -4H-3V20Q-3 27 -9 27H-12Q-16 27 -16 22ZM1 -4H10Q14 -4 14 0V12Q14 17 9 17H1Z",
                b
            )
        ),
        2 => both(
            &(oval(48.0, 154.0, 3.8, 3.8, b)
                + &oval(57.0, 163.0, 3.8, 3.8, b)
                + &oval(62.0, 151.0, 3.8, 3.8, b)),
        ),
        _ => String::new(),
    };
    head += &format!(
        r#"<clipPath id="portrait1">{}</clipPath><g clip-path="url(#portrait1)">{patches}{markings}</g>"#,
        path(base, MILK)
    );
    let feel = match state {
        FaceState::Done => 2,
        FaceState::Working => 0,
        FaceState::Idle => face.mood,
    };
    let eye_color = if panda { MILK } else { BLACK };
    let radius: i32 = if bird { 17 } else { 12 };
    let center: i32 = if bunny { 84 } else { 79 };
    let eye = match feel {
        2 => stroke(&format!("M{} 133q12 -23 24 0", center - 12), eye_color, 8.0),
        3 => stroke(&format!("M{} 128q11 9 22 0", center - 11), eye_color, 7.0),
        _ => {
            let r = if feel == 1 { radius + 2 } else { radius };
            let h = if feel == 1 { radius + 2 } else { 17 };
            oval(center as f32, 129.0, r as f32, h as f32, eye_color)
        }
    };
    let light = if panda || mini || feel > 1 {
        String::new()
    } else {
        oval(center as f32 - 3.5, 123.0, 3.6, 4.0, MILK)
    };
    let lids = |eye: &str, light: &str| {
        format!(
            r#"<g class="lids"><g class="gaze">{}{light}<g transform="translate({} 0)">{light}</g></g></g>"#,
            both(eye),
            240 - center * 2
        )
    };
    let eyes = lids(&eye, &light);
    let shut = if feel < 2 {
        let r = if feel == 1 { radius + 2 } else { radius };
        lids(
            &stroke(&format!("M{} 130h{}", center - r, 2 * r), eye_color, 5.0),
            "",
        )
    } else {
        eyes.clone()
    };
    let cheeks = if face.mark == 2 || mini || panda || owl {
        String::new()
    } else {
        both(&oval(52.0, 151.0, 10.0, 5.0, "#ff838a99"))
    };
    let nose = if bird {
        path(BEAK, "#f49a31")
    } else {
        path(NOSE, BLACK)
    };
    let mouth = if bird {
        String::new()
    } else if feel == 1 {
        oval(120.0, 165.0, 5.0, 6.0, BLACK)
    } else if feel == 2 {
        path("M106 159Q120 163 134 159C134 182 106 182 106 159", BLACK)
            + &path("M111 171Q120 165 129 171Q120 180 111 171", "#f98086")
    } else if cat || bunny {
        stroke("M104 159Q112 168 120 158Q128 168 136 159", BLACK, 5.0)
    } else {
        stroke("M109 161Q120 171 131 161", BLACK, 5.0)
    };
    let frame = if panda { "#9a7359" } else { "#242536" };
    let accessory = match face.gear {
        1 => both(&format!(
            r##"<g transform="rotate(-7 17 141)"><rect x="3" y="106" width="32" height="70" rx="14" fill="#202738"/><rect x="-1" y="111" width="26" height="60" rx="12" fill="#566780"/><rect x="1" y="116" width="18" height="50" rx="9" fill="#354054"/>{}</g>"##,
            stroke("M10 133v14", t, 5.0)
        )),
        2 => {
            both(&format!(
                r##"<circle cx="{center}" cy="129" r="32" fill="#ffffff0c" stroke="{frame}" stroke-width="6"/>{}{}"##,
                stroke(&format!("M{} 124L25 117", center - 32), frame, 6.0),
                stroke(
                    &format!("M{} 119q3 -7 11 -10", center - 21),
                    "#ffffffaa",
                    3.0
                )
            )) + &stroke(
                &format!("M{} 125Q120 120 {} 125", center + 32, 208 - center),
                frame,
                6.0,
            )
        }
        3 => format!(
            r#"<g transform="translate(0 {}) rotate(-11 115 56)">{}{}{}{}</g>"#,
            [0, 12, -7, 3, -4, -12][k],
            stroke("M123 25l-5 -14", "#c35640", 9.0),
            path(
                "M61 69C23 47 76 17 115 17Q168 14 192 44Q208 66 172 72Q119 58 61 69",
                "#ff7960"
            ),
            path("M55 63Q116 43 183 65L176 76Q119 58 61 74Z", "#bc443b"),
            path("M84 39h15l-2 6h-5l-2 10h-6l2-10h-4Zm17 2h5l-3 14h-5Z", MILK)
        ),
        4 => format!(
            r#"<g transform="translate({} {}) rotate(20)">{}{}{}</g>"#,
            [178, 171, 174, 181, 178, 171][k],
            [67, 73, 65, 66, 59, 61][k],
            path(
                "M0 0Q-42 -38 -32 15Q-29 28 0 7Q34 34 32 7Q36 -34 0 0",
                "#e94f72"
            ),
            stroke("M-16 0L-6 4M16 0L6 4", "#b83156", 4.0),
            oval(0.0, 3.0, 9.0, 10.0, "#ff93a8")
        ),
        5 => format!(
            r#"<g transform="translate(120 {})">{}{}{}</g>"#,
            [57, 73, 47, 63, 50, 37][k],
            stroke("M0 3Q0 -13 7 -20", "#389369", 5.0),
            path("M4 -16Q8 -40 37 -33Q30 -9 4 -16", "#82df99"),
            path("M1 -6Q-23 -4 -28 -29Q0 -32 1 -6", "#4dc183")
        ),
        _ => String::new(),
    };
    let band = if face.gear == 1 {
        stroke("M17 133C17 -16 223 -16 223 133", "#303848", 14.0)
            + &stroke("M12 109C32 -14 208 -14 228 109", "#79869a", 5.0)
    } else {
        String::new()
    };
    let glint = |x: f32, y: f32, n: f32| {
        format!(
            r##"<g transform="translate({x} {y}) scale({n})"><path class="twinkle" fill="#ffda74" d="M0 -16Q3 -3 13 0Q3 3 0 16Q-3 3 -13 0Q-3 -3 0 -16"/></g>"##
        )
    };
    let fx = if state == FaceState::Done && !mini {
        glint(17.0, 41.0, 0.88) + &glint(227.0, 59.0, 1.0) + &glint(204.0, 16.0, 0.55)
    } else {
        String::new()
    };
    let hearts = [(-1, 72), (209, 30), (239, 89)]
        .iter()
        .map(|(x, y)| {
            format!(
                r##"<g transform="translate({x} {y})"><path class="heart" d="M0 -4C-8 -16 -22 -4 0 11C22 -4 8 -16 0 -4" fill="#ff7796"/></g>"##
            )
        })
        .collect::<String>();
    let affection = format!(
        r#"<g class="affection">{}{nose}{}</g>"#,
        both(&stroke(
            &format!("M{} 132q11 -21 22 0", center - 11),
            eye_color,
            8.0
        )),
        if bird {
            String::new()
        } else {
            path("M108 159Q120 163 132 159Q120 192 108 159", BLACK)
        }
    );
    Parts {
        shape,
        head,
        band,
        cheeks,
        eyes,
        shut,
        nose,
        mouth,
        affection,
        accessory,
        charm: face.gear >= 3,
        fx,
        hearts,
    }
}

/// The SVG text of one layer of `face` acting out `state` at `size`.
#[must_use]
pub fn svg(face: Face, state: FaceState, size: Size, layer: Layer) -> String {
    let p = parts(face, state, size == Size::Mini);
    let class = match state {
        FaceState::Idle => "rest",
        FaceState::Working => "working",
        FaceState::Done => "done",
    };
    let [x, y, w, h] = size.view_box(face.gear);
    let open = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" class="{}{class}" viewBox="{x} {y} {w} {h}" role="img" aria-label="{} {}">"#,
        if size == Size::Preview {
            "liveface "
        } else {
            ""
        },
        TONES[usize::from(face.tone)],
        SPECIES[usize::from(face.kind)]
    );
    let whole = |eyes: &str, fx: &str| {
        format!(
            r#"{open}<g class="tilt"><g class="bob">{}{}{}<g class="normal"><g class="track">{eyes}</g>{}{}</g><g class="{}">{}</g></g></g>{fx}</svg>"#,
            p.band,
            p.head,
            p.cheeks,
            p.nose,
            p.mouth,
            if p.charm { "charm" } else { "fixed" },
            p.accessory
        )
    };
    match layer {
        Layer::Whole => whole(&p.eyes, ""),
        Layer::Body => whole("", &p.fx),
        Layer::Shut => whole(&p.shut, &p.fx),
        Layer::Eyes => format!(
            r#"{open}<g class="tilt"><g class="bob"><g class="normal"><g class="track">{}</g></g></g></g></svg>"#,
            p.eyes
        ),
        Layer::Loved => format!(
            r#"{open}<g class="tilt"><g class="bob">{}{}{}{}<g class="{}">{}</g></g></g></svg>"#,
            p.band,
            p.head,
            p.cheeks,
            p.affection,
            if p.charm { "charm" } else { "fixed" },
            p.accessory
        ),
        Layer::Hearts => format!("{open}{}</svg>", p.hearts),
        Layer::Edge(width) => format!(
            r##"{open}<g stroke="#000000" stroke-width="{width}" stroke-linejoin="round">{}</g></svg>"##,
            p.shape
        ),
    }
}
