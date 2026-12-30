//! Requests in which something looks wrong, for the snapshot runner. The sentences are the computer's;
//! every address in them is made up and leads nowhere.
use serde_json::{Value, json};

use super::approval_scenes::{request, waiting};
use crate::State;

const ORDER: &str = "Hello,\n\nPlease send 20 kg of Gayo beans this week, as last month.\n\nThank you,\nDina";

/// One strange thing, as the computer tells of it.
fn finding(kind: &str, about: &str, value: Option<&str>, says: &str) -> Value {
    json!({"kind": kind, "about": about, "value": value, "says": says})
}

fn alike() -> Value {
    let says = "New here: orders@roaster-pay.example. It looks like roaster.example, which you know, but is not the same.";
    finding("alike", "to", Some("orders@roaster-pay.example"), says)
}

fn link() -> Value {
    let says = "The link says kopiarunika.example/pay but goes to pay.arunika-kopi.example.";
    finding("link", "words", Some("pay.arunika-kopi.example"), says)
}

fn account() -> Value {
    finding("account", "to", Some("8877 001 223"), "First time to account 8877 001 223. It stood in a mail Mia read.")
}

fn amount() -> Value {
    finding("amount", "amount", Some("Rp 2.040.000"), "Rp 2.040.000 is ten times the Rp 204.000 you wrote.")
}

fn stranger() -> Value {
    finding("new", "to", Some("jual@biji.example"), "New here: jual@biji.example. It stood on a page Leo read.")
}

fn short() -> Value {
    finding("short", "words", Some("bit.ly/3kopi"), "bit.ly/3kopi is a short link. It hides where it goes.")
}

/// `entry` with what looks wrong in it, as a computer sends it that looks.
fn strange(mut entry: Value, findings: Vec<Value>) -> Value {
    if entry["alwaysAsks"].is_null() {
        entry["alwaysAsks"] = json!("check_first");
    }
    entry["findings"] = Value::Array(findings);
    entry["needsScreen"] = json!(true);
    entry["canCheck"] = json!(true);
    entry
}

/// A mail of Mia's, waiting in her chat.
fn mail(s: &mut State, title: &str, to: &str, subject: &str, body: &str, findings: Vec<Value>) {
    let entry = request("perm-mia", "mia", "crew-mia", 1, title, "mcp__gmail__send_email", "gmail", Some(body), None);
    let entry = if findings.is_empty() { entry } else { strange(entry, findings) };
    waiting(s, entry, Some(json!({"to": to, "subject": subject, "body": body})));
}

const ORDER_TITLE: &str = "Send the order to the roaster";

/// The request of [`order`] with the words of [`ORDER`].
fn mia_order() -> Value {
    request("perm-mia", "mia", "crew-mia", 1, ORDER_TITLE, "mcp__gmail__send_email", "gmail", Some(ORDER), None)
}

fn order(s: &mut State, body: &str, findings: Vec<Value>) {
    mail(s, ORDER_TITLE, "orders@roaster-pay.example", "Order for December", body, findings);
}

/// `--scene crew-check-alike`: an address that is almost the roaster's.
pub fn alike_scene(s: &mut State) {
    order(s, ORDER, vec![alike()]);
}

/// `--scene crew-check-alike-light`: the light theme.
pub fn alike_light_scene(s: &mut State) {
    alike_scene(s);
    s.dark = false;
}

/// `--scene crew-check-amount`: ten times what the person wrote, in a mail with a file.
pub fn amount_scene(s: &mut State) {
    let body = "Halo Bu Sari, berikut invoice 0412 sebesar Rp 2.040.000. Terima kasih!";
    let entry = request("perm-mia", "mia", "crew-mia", 1, "Send invoice 0412 to Bu Sari", "mcp__gmail__send_email", "gmail", Some(body), None);
    let raw = json!({"to": "sari@tokosari.example", "subject": "Invoice 0412", "body": body, "attachments": ["/home/dina/invoices/0412.pdf"]});
    waiting(s, strange(entry, vec![amount()]), Some(raw));
}

/// `--scene crew-check-asked`: the moment after "Ask Mia to check": nothing went out, and she looks.
pub fn asked_scene(s: &mut State) {
    alike_scene(s);
    let mut entry = strange(mia_order(), vec![alike()]);
    let now = crate::ids::now_ms() as u64;
    entry["state"] = json!("answered");
    entry["resolvedAt"] = json!(now);
    entry["answer"] = json!({"optionId": "reject", "at": now, "edited": false, "checkAt": now, "followUp": "queued"});
    s.session.chat.acp.pending_permissions.clear();
    s.rail.live.activity.replace(json!({"sessions": {}})).expect("scene activity");
    s.crew_requests_watched(&json!({"requests": [entry]}));
}

/// `--scene crew-check-again`: she looked, and asks once more with the same address.
pub fn again_scene(s: &mut State) {
    alike_scene(s);
    let mut entry = strange(mia_order(), vec![alike()]);
    entry["canCheck"] = json!(false);
    entry["lookedAgain"] = json!("Mia looked again and still uses it.");
    s.crew_ui.approvals.apply(&json!({"requests": [entry]})).expect("scene requests");
}

/// `--scene crew-check-link`: the words of a link name another site than it goes to.
pub fn link_scene(s: &mut State) {
    let body = "Halo Bu Sari, pesanannya bisa dibayar di kopiarunika.example/pay. Terima kasih!";
    mail(s, "Send the payment link to Bu Sari", "sari@tokosari.example", "Pembayaran pesanan 1204", body, vec![link()]);
}

/// `--scene crew-check-account`: money to an account that nothing went to yet.
pub fn account_scene(s: &mut State) {
    let entry = request("perm-mia", "mia", "crew-mia", 1, "Pay the roaster's bill", "mcp__bank__send_money", "bank", None, Some("payments"));
    let raw = json!({"account": "8877 001 223", "amount": "Rp 4.500.000", "note": "20 kg Gayo, December"});
    waiting(s, strange(entry, vec![account()]), Some(raw));
}

/// `--scene crew-check-button`: the person sent words of an AI, such as a button. The payment goes to
/// somebody else than they said and is another amount, both long.
pub fn button_scene(s: &mut State) {
    let entry = request("perm-mia", "mia", "crew-mia", 1, "Pay the roaster's bill", "mcp__paypal__send_payout", "paypal", None, Some("payments"));
    let raw = json!({"receiver": "billing@arunika-roastery-partners.example", "amount": "Rp 1.350.500.000", "note": "Gayo beans, December"});
    let to = "Your message said accounts.receivable@arunika-roastery.example. This goes to billing@arunika-roastery-partners.example.";
    let pays = "Your message said Rp 1.257.500.000,00. This pays Rp 1.350.500.000.";
    let new = "New here: billing@arunika-roastery-partners.example. It stood in a mail Mia read.";
    let findings = vec![
        finding("new", "to", Some("billing@arunika-roastery-partners.example"), new),
        finding("elsewhere", "to", Some("billing@arunika-roastery-partners.example"), to),
        finding("amount", "amount", Some("Rp 1.350.500.000"), pays),
    ];
    waiting(s, strange(entry, findings), Some(raw));
}

/// `--scene crew-check-button-light`: the light theme.
pub fn button_light_scene(s: &mut State) {
    button_scene(s);
    s.dark = false;
}

/// `--scene crew-check-several`: three things at once, which all stand there.
pub fn several_scene(s: &mut State) {
    let body = "Hello,\n\nPlease send 20 kg of Gayo beans. We paid Rp 2.040.000 at kopiarunika.example/pay.\n\nThank you,\nDina";
    order(s, body, vec![alike(), link(), amount()]);
}

/// `--scene crew-check-many`: more than three, the rest one press away.
pub fn many_scene(s: &mut State) {
    let body = "Hello,\n\nPlease send 20 kg of Gayo beans. We paid Rp 2.040.000 at kopiarunika.example/pay, to account 8877 001 223. \
        The receipt is at bit.ly/3kopi.\n\nThank you,\nDina";
    order(s, body, vec![alike(), link(), account(), amount(), short()]);
}

/// `--scene crew-check-many-open`: the same after that press.
pub fn many_open_scene(s: &mut State) {
    many_scene(s);
    s.crew_ui.approval.checks_open.insert("perm-mia".into());
}

/// `--scene crew-check-edit`: writing other words does not change who gets them.
pub fn edit_scene(s: &mut State) {
    alike_scene(s);
    s.crew_approval_edit_open("perm-mia");
}

/// `--scene crew-check-group`: Raka's mail in a group's turn.
pub fn group_scene(s: &mut State) {
    super::room_scenes::group_approval_scene(s);
    let body = "Hi, could you print 200 cards for the weekend promo? The file follows tonight.";
    let mut entry = request("perm-raka", "raka", "crew-raka", 2, "Send the promo to the print shop", "mcp__gmail__send_email", "gmail", Some(body), None);
    entry["turnId"] = json!("crew-t-raka");
    let says = "You wrote cetak@kartukita.example. This goes to cetak@kartukita-id.example.";
    let entry = strange(entry, vec![finding("elsewhere", "to", Some("cetak@kartukita-id.example"), says)]);
    s.crew_ui.approvals.apply(&json!({"requests": [entry]})).expect("scene requests");
}

/// `--scene crew-check-today`: the open card has something, and so have the rows under it.
pub fn today_scene(s: &mut State) {
    super::today_waiting_day_scene(s);
    today(s);
}

fn today(s: &mut State) {
    let mail = "mcp__gmail__send_email";
    let leo = request("perm-leo", "leo", "crew-leo", 30, "Send the order to the bean seller", mail, "gmail", Some(ORDER), None);
    let raka = request("perm-raka", "raka", "crew-raka", 20, "Post the weekend promo on Instagram", "mcp__instagram__publish_post", "instagram", None, None);
    let bima = request("perm-bima", "bima", "crew-bima", 8, "Send invoice 0412 to Bu Sari", mail, "gmail", None, None);
    let requests = [strange(leo, vec![stranger()]), strange(raka, vec![short()]), strange(bima, vec![amount()])];
    s.crew_ui.approvals.apply(&json!({"requests": requests})).expect("scene requests");
}

/// `--scene code-crew-check`: Mia's chat, in Code.
pub fn code_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, alike_scene);
    s.show_home_chat_in_code("crew-mia");
}

/// `--scene crew-check-rtl`: an address keeps its order between words that run the other way. The
/// computer's sentences are English today; this one is Arabic to show that.
pub fn rtl_scene(s: &mut State) {
    let body = "مرحبا ليلى،\n\nطلبك جاهز، ويمكنك استلامه غدا.\n\nشكرا،\nDina";
    let says = "كتبت layla@bint.example. هذه الرسالة تذهب إلى layla@bint-shop.example.";
    let findings = vec![finding("elsewhere", "to", Some("layla@bint-shop.example"), says)];
    mail(s, "Send the reply to ليلى", "layla@bint-shop.example", "طلب 1204", body, findings);
}

/// `--scene crew-check-older-host`: a computer that looks for nothing sends the request alone.
pub fn older_host_scene(s: &mut State) {
    order(s, ORDER, Vec::new());
}

/// `--scene crew-check-command`: a command that may send a mail, which nobody looks into.
pub fn command_scene(s: &mut State) {
    let command = "mail -s 'Order for December' orders@roaster.example < order.txt";
    let mut entry = request("perm-mia", "mia", "crew-mia", 1, "mail …", "Bash", "", None, None);
    entry["mcpServer"] = Value::Null;
    entry["kind"] = json!("execute");
    entry["preview"] = json!(r#"[{"fieldBytes":7,"value":"[text: 63 bytes]"},{"hidden":0}]"#);
    waiting(s, entry, Some(json!({"command": command})));
}
