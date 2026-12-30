//! One self-contained, script-free print document for both preview and export.
//! All measurements are millimetres. A printed card never contains a server URL.
use super::{
    ApiError, ApiResult, AppState, Deserialize, Json, Principal, State, Value, bad, cards,
    face::{self, Face, Look, Palette, Plan, Rgb},
    json, login,
    selection::Info,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{fmt::Write as _, sync::LazyLock};

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Format {
    #[default]
    Wallet,
    Square,
    Postcard,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Paper {
    #[default]
    A4,
    Letter,
    Single,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Style {
    #[default]
    Paper,
    Ink,
    Sleeve,
}

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Job {
    cards: Vec<String>,
    format: Format,
    paper: Paper,
    style: Style,
    crop_marks: bool,
    artwork: bool,
}

impl Default for Job {
    fn default() -> Self {
        Self {
            cards: vec![],
            format: Format::Wallet,
            paper: Paper::A4,
            style: Style::Paper,
            crop_marks: true,
            artwork: true,
        }
    }
}
struct Layout {
    page: (f32, f32),
    plan: Plan,
    cols: usize,
    rows: usize,
    class: &'static str,
}

impl Job {
    fn layout(&self) -> Layout {
        let (plan, class) = match self.format {
            Format::Wallet => (
                Plan {
                    size: (85.6, 54.),
                    cover: (4., 4., 27.),
                    disc: (56.5, 23., 27.5, 14.),
                    arm: [(79., 45.), (78.1, 32.), (73.2, 27.)],
                },
                "wallet",
            ),
            Format::Square => (
                Plan {
                    size: (88., 88.),
                    cover: (5., 5., 44.),
                    disc: (66.5, 27., 31., 16.),
                    arm: [(80., 74.), (81., 52.), (74.5, 44.5)],
                },
                "square",
            ),
            Format::Postcard => (
                Plan {
                    size: (148., 100.),
                    cover: (7., 7., 54.),
                    disc: (99., 39., 42., 22.),
                    arm: [(135., 83.), (134., 60.), (123.8, 50.4)],
                },
                "postcard",
            ),
        };
        let (page, cols, rows) = match self.paper {
            Paper::Single => (plan.size, 1, 1),
            Paper::Letter | Paper::A4 => {
                let letter = matches!(self.paper, Paper::Letter);
                let page = if letter { (215.9, 279.4) } else { (210., 297.) };
                let (cols, rows) = match self.format {
                    Format::Wallet => (2, 4),
                    Format::Square => (2, if letter { 2 } else { 3 }),
                    Format::Postcard => (1, 2),
                };
                (page, cols, rows)
            }
        };
        Layout {
            page,
            plan,
            cols,
            rows,
            class,
        }
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The cover as an image element, with its dominant and vibrant colours.
struct Cover {
    image: String,
    colours: Option<(Rgb, Rgb)>,
}

async fn art(s: &AppState, id: i64, size: u32) -> ApiResult<Option<Cover>> {
    let row: Option<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT hash,palette_dominant,palette_vibrant FROM artwork WHERE id=?")
            .bind(id)
            .fetch_optional(&s.db)
            .await?;
    if let Some((hash, dominant, vibrant)) = row
        && let Ok(bytes) = s.artwork.read(&hash, Some(size)).await
    {
        let colour = |hex: Option<String>| hex.as_deref().and_then(face::parse);
        return Ok(Some(Cover {
            image: format!(
                r#"<img alt="" src="data:image/jpeg;base64,{}">"#,
                STANDARD.encode(bytes)
            ),
            colours: colour(dominant).zip(colour(vibrant)),
        }));
    }
    Ok(None)
}

/// What the text says: the printed label, then what it points to. Counts and
/// other details that change after printing stay off the card.
fn second_line(label: &str, info: &Info) -> String {
    let artist = if info.kind == "album" {
        info.subtitle.as_str()
    } else {
        ""
    };
    let title = if label == info.title { "" } else { &info.title };
    match (title, artist) {
        ("", other) | (other, "") => other.into(),
        (title, artist) => format!("{title} · {artist}"),
    }
}

fn card_html(
    id: &str,
    uri: &str,
    label: &str,
    info: &Info,
    job: &Job,
    cover: Option<&Cover>,
) -> ApiResult<String> {
    let layout = job.layout();
    let look = match job.style {
        Style::Paper => Look::Paper,
        Style::Ink => Look::Ink,
        Style::Sleeve => Look::Sleeve,
    };
    let seed = u8::from_str_radix(&id[..2], 16).unwrap_or_default();
    let palette = Palette::new(look, cover.and_then(|c| c.colours), seed);
    let (under, over) = face::draw(&Face {
        plan: &layout.plan,
        look,
        palette: &palette,
        kind: info.kind,
        id,
        uri,
        seed,
        has_cover: cover.is_some(),
    })
    .map_err(ApiError::Internal)?;
    let size = if label.chars().count() > 24 {
        "long"
    } else {
        ""
    };
    let second = escape(&second_line(label, info));
    let second = if second.is_empty() {
        second
    } else {
        format!(r#"<span dir="auto">{second}</span>"#)
    };
    Ok(format!(
        r#"<div class="trim"><article style="--text:{};--muted:{}">{under}{}{over}<div class="caption"><small>{}</small><strong class="{size}" dir="auto">{}</strong>{second}</div></article></div>"#,
        face::css(palette.text),
        face::css(palette.muted),
        cover.map_or("", |c| c.image.as_str()),
        info.kind,
        escape(label),
    ))
}

/// The app's own typefaces, so an exported sheet looks the same everywhere.
/// Other scripts fall back to the fonts of the device that prints.
static FONTS: LazyLock<String> = LazyLock::new(|| {
    const LATIN: &str = "U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+0304,U+0308,U+0329,U+2000-206F,U+20AC,U+2122,U+2212";
    const EXTENDED: &str = "U+0100-02BA,U+02BD-02C5,U+02C7-02CC,U+02CE-02D7,U+02DD-02FF,U+1D00-1DBF,U+1E00-1E9F,U+1EF2-1EFF,U+2C60-2C7F,U+A720-A7FF";
    let mut css = String::new();
    for (family, range, bytes) in [
        (
            "Bricolage Grotesque",
            LATIN,
            include_bytes!("fonts/bricolage-grotesque-latin-wght-normal.woff2").as_slice(),
        ),
        (
            "Bricolage Grotesque",
            EXTENDED,
            include_bytes!("fonts/bricolage-grotesque-latin-ext-wght-normal.woff2"),
        ),
        (
            "Hanken Grotesk",
            LATIN,
            include_bytes!("fonts/hanken-grotesk-latin-wght-normal.woff2"),
        ),
        (
            "Hanken Grotesk",
            EXTENDED,
            include_bytes!("fonts/hanken-grotesk-latin-ext-wght-normal.woff2"),
        ),
        (
            "Martian Mono",
            LATIN,
            include_bytes!("fonts/martian-mono-latin-wght-normal.woff2"),
        ),
    ] {
        let _ = write!(
            css,
            r#"@font-face{{font-family:"{family}";font-weight:200 800;unicode-range:{range};src:url(data:font/woff2;base64,{}) format("woff2")}}"#,
            STANDARD.encode(bytes)
        );
    }
    css
});

fn document(job: &Job, items: &[String]) -> Value {
    let layout = job.layout();
    let ((pw, ph), (cw, ch)) = (layout.page, layout.plan.size);
    let (cols, rows) = (layout.cols, layout.rows);
    let (left, top, side) = layout.plan.cover;
    let per_page = cols * rows;
    let style = match job.style {
        Style::Paper => "paper",
        Style::Ink => "ink",
        Style::Sleeve => "sleeve",
    };
    let marks = if matches!(job.paper, Paper::Single) {
        "single"
    } else if job.crop_marks {
        "marks"
    } else {
        ""
    };
    let mut html = format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>Tonearm music cards</title><style>
@page {{size:{pw}mm {ph}mm;margin:0}}
:root{{--pw:{pw}mm;--ph:{ph}mm;--w:{cw}mm;--h:{ch}mm;--cols:{cols};--rows:{rows};--cover-x:{left}mm;--cover-y:{top}mm;--cover:{side}mm}}
{}{}</style><body class="{} {style} {marks}">"#,
        *FONTS,
        include_str!("cards.css"),
        layout.class
    );
    for chunk in items.chunks(per_page) {
        html.push_str("<section>");
        for item in chunk {
            html.push_str(item);
        }
        html.push_str("</section>");
    }
    html.push_str("</body></html>");
    json!({"html":html,"pageWidthMm":pw,"pageHeightMm":ph,"widthMm":cw,"heightMm":ch,
        "pages":items.len().div_ceil(per_page),"perPage":per_page})
}

#[utoipa::path(post,path="/jukebox/print",tag="jukebox",request_body=Value,responses((status=200,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn render(
    State(s): State<AppState>,
    p: Principal,
    Json(job): Json<Job>,
) -> ApiResult<Json<Value>> {
    render_job(s, Access::Owner(login(&p)?), job).await
}

pub(super) enum Access {
    Owner(i64),
    Admin,
}

pub(super) async fn render_job(s: AppState, access: Access, job: Job) -> ApiResult<Json<Value>> {
    if !(1..=24).contains(&job.cards.len()) {
        return Err(bad("Print 1–24 cards at a time."));
    }
    let mut items = Vec::new();
    let mut total = 0;
    for id in &job.cards {
        let card = match access {
            Access::Owner(user) => {
                let card = cards::lookup(&s, user, id).await?;
                if card.owner != user {
                    return Err(ApiError::Forbidden);
                }
                card
            }
            Access::Admin => super::admin::card(&s, id).await?,
        };
        let info = card.info(&s).await?;
        let image = if job.artwork
            && let Some(artwork) = info.artwork_id
        {
            art(
                &s,
                artwork,
                if matches!(job.format, Format::Wallet) {
                    512
                } else {
                    1024
                },
            )
            .await?
        } else {
            None
        };
        let item = card_html(
            &card.id,
            &card.uri(),
            &card.label,
            &info,
            &job,
            image.as_ref(),
        )?;
        total += item.len();
        if total > 16_000_000 {
            return Err(bad("Choose fewer cards or turn off artwork."));
        }
        items.push(item);
    }
    Ok(Json(document(&job, &items)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::{tiny_skia, usvg};

    /// Every size and style must scan at a phone camera's modest resolution,
    /// with bright and dark covers and without one.
    #[test]
    fn styled_codes_scan() {
        let colours = ["#ffffff", "#f7e04a", "#101010", "#3355ff", ""].map(face::parse);
        for format in [Format::Wallet, Format::Square, Format::Postcard] {
            for look in [Look::Paper, Look::Ink, Look::Sleeve] {
                for (n, colour) in colours.into_iter().enumerate() {
                    let id = format!("{:032x}", 0x9f3a_61c2_d4e8_570b_u128.pow(2) + n as u128);
                    let uri = format!("tonearm://card/{id}");
                    let plan = Job {
                        format,
                        ..Job::default()
                    }
                    .layout()
                    .plan;
                    let palette = Palette::new(look, colour.map(|c| (c, c)), 7);
                    let (under, over) = face::draw(&Face {
                        plan: &plan,
                        look,
                        palette: &palette,
                        kind: "album",
                        id: &id,
                        uri: &uri,
                        seed: 7,
                        has_cover: colour.is_some(),
                    })
                    .unwrap();
                    // About six pixels per module of the code.
                    let scale = 200. / (plan.disc.3 * face::CODE);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let [w, h] = [plan.size.0, plan.size.1].map(|v| (v * scale) as u32);
                    let mut map = tiny_skia::Pixmap::new(w, h).unwrap();
                    for layer in [under, over] {
                        let svg =
                            layer.replacen("<svg", r#"<svg xmlns="http://www.w3.org/2000/svg""#, 1);
                        let options = usvg::Options::default();
                        let tree =
                            usvg::Tree::from_str(&svg, &options, &usvg::Resolvers::default())
                                .unwrap();
                        let transform = tiny_skia::Transform::from_scale(scale, scale);
                        resvg::render(&tree, transform, &mut map.as_mut());
                    }
                    let grey: Vec<u8> = map.data().chunks(4).map(|p| p[1]).collect();
                    let mut image = rqrr::PreparedImage::prepare_from_greyscale(
                        w as usize,
                        h as usize,
                        |x, y| grey[y * w as usize + x],
                    );
                    let read = image
                        .detect_grids()
                        .iter()
                        .any(|g| g.decode().is_ok_and(|(_, text)| text == uri));
                    assert!(read, "{} {n}", plan.size.0);
                }
            }
        }
    }

    /// The label always carries dark-on-light modules and readable text.
    #[test]
    fn colours_stay_readable() {
        for look in [Look::Paper, Look::Ink, Look::Sleeve] {
            for hex in [
                "#ffffff", "#000000", "#ffff00", "#00ffff", "#ff0000", "#0000ff", "#808080",
            ] {
                let c = face::parse(hex).unwrap();
                let p = Palette::new(look, Some((c, c)), 0);
                let [code, text, muted] = p.contrasts();
                assert!(
                    code >= 7. && text >= 7. && muted >= 4.5,
                    "{hex} {code} {text} {muted}"
                );
            }
        }
    }

    fn save(path: &std::path::Path, job: &Job, items: &[String]) {
        let sheet = document(job, items);
        std::fs::write(path, sheet["html"].as_str().unwrap()).unwrap();
    }

    /// Writes sheets to look at: `CARD_PROOFS=<folder> cargo test proofs`.
    #[test]
    fn proofs() {
        let Some(dir) = std::env::var_os("CARD_PROOFS").map(std::path::PathBuf::from) else {
            return;
        };
        let covers: Vec<_> = std::fs::read_to_string(dir.join("covers.txt"))
            .unwrap()
            .lines()
            .map(|l| {
                let mut l = l.split(' ');
                Cover {
                    colours: face::parse(l.next().unwrap()).zip(face::parse(l.next().unwrap())),
                    image: format!(
                        r#"<img alt="" src="data:image/jpeg;base64,{}">"#,
                        l.next().unwrap()
                    ),
                }
            })
            .collect();
        let cards = [
            (
                "album",
                "Quiet Machinery",
                "Lena Osk",
                "Quiet Machinery",
                Some(0),
            ),
            (
                "album",
                "Harbour Lights",
                "The Northern Sound",
                "Sunday morning",
                Some(1),
            ),
            (
                "album",
                "Signal Fires",
                "The Northern Sound",
                "Signal Fires",
                Some(2),
            ),
            (
                "album",
                "A Room With No Echo and Other Recordings",
                "Lena Osk",
                "A Room With No Echo and Other Recordings",
                Some(3),
            ),
            ("playlist", "Late drive home", "", "Late drive home", None),
            ("station", "Slow mornings", "", "Slow mornings", None),
            ("scene", "Movie night", "", "Movie night", None),
            ("album", "Ember", "Pale Fires", "Ember", None),
        ];
        for (f, format) in [
            ("wallet", Format::Wallet),
            ("square", Format::Square),
            ("postcard", Format::Postcard),
        ] {
            for (n, style) in [
                ("paper", Style::Paper),
                ("ink", Style::Ink),
                ("sleeve", Style::Sleeve),
            ] {
                let job = Job {
                    format,
                    style,
                    ..Job::default()
                };
                let items: Vec<_> = cards
                    .iter()
                    .enumerate()
                    .map(|(i, (kind, title, subtitle, label, cover))| {
                        let id = format!("{:02x}{}", i * 37 % 256, "9f3a61c2d4".repeat(3));
                        let info = Info {
                            kind,
                            title: (*title).into(),
                            subtitle: (*subtitle).into(),
                            artwork_id: None,
                        };
                        card_html(
                            &id,
                            &format!("tonearm://card/{id}"),
                            label,
                            &info,
                            &job,
                            cover.map(|c: usize| &covers[c]),
                        )
                        .unwrap()
                    })
                    .collect();
                save(&dir.join(format!("{f}-{n}.html")), &job, &items);
                let one = Job {
                    paper: Paper::Single,
                    ..job
                };
                save(&dir.join(format!("{f}-{n}-one.html")), &one, &items[..1]);
            }
        }
    }
}
