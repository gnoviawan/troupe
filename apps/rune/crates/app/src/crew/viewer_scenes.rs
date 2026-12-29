//! Scenes of the open file over a page of Crew, for the snapshot runner.

use model::crew_viewer::Trouble;
use ui::viewers::PdfDoc;

use super::about_scenes::{HOME, memory_scene};
use super::routine_scenes::today;
use super::viewer::{Handed, Since, Stage};
use crate::State;

/// Two pages that were written for this scene.
pub(super) const INVOICE: &[u8] = include_bytes!("scene-invoice.pdf");
const LONG: &str = "Invoices of December for the cafes in Bandung and Jakarta 0412.pdf";
const TEMPLATES: &str = "# Reply templates

Short answers for the questions that come every day. Change the words in *italics* before you send one.

## When does the shop close?

We are open from 08:00 to 17:00, and on Sunday from 09:00 to 15:00. The last order is half an hour before that.

## Can I order for a cafe?

Yes, from five bags. These are the prices for this month:

| Coffee | From 5 bags | From 20 bags |
|---|---|---|
| Gayo Wine, 250 g | 85.000 | 78.000 |
| Toraja Sapan, 250 g | 92.000 | 86.000 |
| House blend, 1 kg | 240.000 | 225.000 |

## A bag arrived damaged

1. Say sorry, and ask for a picture of the bag.
2. Send a new one with the next delivery.
3. Tell *Bima* which delivery it was.
";

/// A file of Mia's, over her About page.
fn of_mia(name: &str) -> Handed {
    let at = today((8 * 60 + 14) * 60_000);
    Handed { places: vec![format!("{HOME}/{name}")], name: name.to_owned(), by: Some("Mia".to_owned()), at: Some(at as f64), ..Handed::default() }
}

fn page(s: &mut State) {
    memory_scene(s);
    s.session.status = client::link::Status::Live;
}

fn invoice(s: &mut State, since: Since) {
    page(s);
    let doc = PdfDoc::open(INVOICE.to_vec()).expect("the scene's own file");
    s.stand_pdf(of_mia("Invoice 0412.pdf"), doc, since);
}

fn shows(s: &mut State, name: &str, stage: Stage) {
    page(s);
    s.stand_viewer(of_mia(name), stage, Since::Same);
}

/// `--scene crew-viewer-pdf`: an invoice, over the page it was opened from.
pub fn pdf_scene(s: &mut State) {
    invoice(s, Since::Same);
}

/// `--scene crew-viewer-pdf-light`: the same in the light theme.
pub fn pdf_light_scene(s: &mut State) {
    pdf_scene(s);
    s.dark = false;
}

/// `--scene crew-viewer-changed`: Mia changed the invoice while it was open.
pub fn changed_scene(s: &mut State) {
    invoice(s, Since::Changed);
}

/// `--scene crew-viewer-text`: a Markdown file as reading.
pub fn text_scene(s: &mut State) {
    shows(s, "Reply templates.md", Stage::Words(TEMPLATES.to_owned()));
}

/// `--scene crew-viewer-coming`: a file with a long name is on its way.
pub fn coming_scene(s: &mut State) {
    shows(s, LONG, Stage::Coming);
}

/// `--scene crew-viewer-cannot`: a table that needs an app of its own, away from the computer.
pub fn cannot_scene(s: &mut State) {
    shows(s, "Price list.xlsx", Stage::Not(Trouble::Kind));
}

/// `--scene crew-viewer-too-big`: more than comes over the line.
pub fn too_big_scene(s: &mut State) {
    shows(s, "Menu with all pictures.pdf", Stage::Not(Trouble::TooBig));
}

/// `--scene crew-viewer-failed`: the computer could not read it, and it can be asked again.
pub fn failed_scene(s: &mut State) {
    shows(s, "Invoice 0412.pdf", Stage::Not(Trouble::Unread));
}
