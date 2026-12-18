//! Settings > App > Remote access: the copy table, the one status vocabulary, and the status
//! card's state (#2840 spec sections 2.3, 4, 5.2 and 7).
//!
//! `REMOTE_ACCESS_COPY` mirrors React's `remote-access-copy.ts` key for key and string for
//! string; `parity-checklist.test.ts` and `remote_access_tests.rs` compare the two. The status
//! function is checked against the shared vectors in
//! `src/shared/remote-access/status-vectors.json`, which the TS tests read too.
//!
//! Placeholders are `{name}`, `{login}`, `{url}`, `{lanUrl}`, `{n}`, `{max}`, `{device}`,
//! `{code}`, `{platform}`, `{rel}`, `{server}`, `{hostId}`, `{left}` (free spots left) and `{app}`
//! (the Troupe Connect app address without its scheme); fill them with [`fill`].

use troupe_protocol::ws::DeviceAccess;

use crate::device_trust::RemotePolicy;

/// The page id (`REMOTE_ACCESS_PAGE_ID`).
pub const PAGE: &str = "remote-access";
/// The retired page id; it stays an alias so old links and search hits work.
pub const ALIAS_PAGE: &str = "troupe-connect";

/// Row anchors, the same keys in both clients (`REMOTE_ACCESS_ANCHORS`).
pub mod anchor {
    pub const STATUS: &str = "remote-access-status";
    pub const ACCOUNT: &str = "remote-access-account";
    pub const THIS_COMPUTER: &str = "remote-access-this-computer";
    pub const NAME: &str = "remote-access-name";
    pub const REACHABLE: &str = "remote-access-reachable";
    pub const DEVICES: &str = "remote-access-devices";
    pub const DEVICE_WRITES: &str = "remote-access-device-writes";
    pub const DEVICE_APPROVAL: &str = "remote-access-device-approval";
    pub const ADD_DEVICE: &str = "remote-access-add-device";
    pub const COMPUTERS: &str = "remote-access-computers";
    pub const CONNECTION: &str = "remote-access-connection";
    pub const E2EE_ONLY: &str = "remote-access-e2ee-only";
    pub const WEB_ADDRESS: &str = "remote-access-web-address";
    pub const LAN: &str = "remote-access-lan";
    pub const ADVANCED: &str = "remote-access-advanced";
    pub const SERVER_URL: &str = "remote-access-server-url";
    pub const TOKEN_SIGN_IN: &str = "remote-access-token-sign-in";
    pub const WORKSPACE_FOLDER: &str = "remote-access-workspace-folder";
}

/// The old Troupe Connect anchors and where they now live (`TROUPE_CONNECT_ANCHOR_ALIASES`).
pub const TROUPE_CONNECT_ANCHOR_ALIASES: &[(&str, &str)] = &[
    ("troupe-connect-account", anchor::ACCOUNT),
    ("troupe-connect-this-computer", anchor::THIS_COMPUTER),
    ("troupe-connect-fleet", anchor::COMPUTERS),
    ("troupe-connect-e2ee-only", anchor::E2EE_ONLY),
    ("troupe-connect-workspace-folder", anchor::WORKSPACE_FOLDER),
    ("troupe-connect-server-url", anchor::SERVER_URL),
    ("troupe-connect-allow-full-control", anchor::DEVICE_WRITES),
];

/// Where an old Troupe Connect anchor now lives; other anchors are returned as they are.
#[must_use]
pub fn resolve_anchor(key: &str) -> &str {
    TROUPE_CONNECT_ANCHOR_ALIASES.iter().find(|(old, _)| *old == key).map_or(key, |(_, new)| new)
}

/// Every user-visible string of the page, by React's key.
pub const REMOTE_ACCESS_COPY: &[(&str, &str)] = &[
    ("page.title", "Remote access"),
    ("page.description", "Open this computer from your phone or another computer, and choose what those devices can do."),
    ("status.notSetUp.title", "Remote access is off"),
    ("status.notSetUp.body", "Set it up once, then open this computer from any phone or browser."),
    ("status.notSetUp.action", "Set up remote access"),
    ("status.connecting.title", "Connecting {name}…"),
    ("status.connecting.body", "This takes a few seconds."),
    ("status.online.title", "{name} is online"),
    ("status.online.body", "Your devices can open it at app.usetroupe.dev."),
    ("status.onlineViewOnly.body", "Your devices can open it at app.usetroupe.dev. They can only view."),
    ("status.onlineViewOnly.link", "Let devices make changes"),
    ("status.onlineChanges.body", "Your devices can open it at app.usetroupe.dev and make changes."),
    ("status.onlineWebOnly.body", "Devices you pair can open it at {url}."),
    ("status.openOnAnotherDevice", "Open on another device"),
    ("status.signedOut.title", "You were signed out"),
    ("status.signedOut.body", "Your Troupe Connect session ended."),
    ("status.signedOut.action", "Sign in again"),
    ("status.limit.title", "{n} of {max} computers"),
    ("status.limit.body", "You've linked {n} of {max} computers. Disconnect one below or upgrade to Pro."),
    ("status.limit.link", "Show my computers"),
    ("status.linkLost.title", "Troupe Connect lost {name}'s link"),
    ("status.linkLost.body", "Your devices cannot reach it through Troupe Connect until you link it again."),
    ("status.linkLost.action", "Link again"),
    ("status.adminOff.title", "Turned off by your admin"),
    ("status.adminOff.body", "Your administrator turned it off on this computer."),
    ("account.title", "Account"),
    ("account.description", "Troupe Connect uses your GitHub account to find your computers. Nothing else is shared."),
    ("account.signIn", "Sign in with GitHub"),
    ("account.signIn.description", "Free for up to {max} computers. Phones and browsers don't count."),
    ("account.signingIn", "Finish signing in in your browser…"),
    ("account.cancel", "Cancel"),
    ("account.continueToGithub", "Continue to GitHub"),
    ("account.login", "@{login}"),
    ("account.signOut", "Sign out"),
    ("account.error", "Couldn't sign in. Try again."),
    ("account.tryAgain", "Try again"),
    ("thisComputer.title", "This computer"),
    ("thisComputer.name", "Name"),
    ("thisComputer.name.description", "Shown on your other devices and in the computer picker."),
    ("thisComputer.save", "Save"),
    ("thisComputer.reachable", "Reachable through Troupe Connect"),
    ("thisComputer.reachable.on", "Your signed-in devices can open {name} while Troupe is running."),
    ("thisComputer.reachable.signedOut", "Sign in with GitHub first."),
    ("thisComputer.reachable.signIn", "Sign in"),
    ("thisComputer.reachable.limit", "You've linked {n} of {max} computers. Disconnect one under Your computers, or upgrade to Pro."),
    ("thisComputer.route.connect", "Reached through Troupe Connect"),
    ("thisComputer.route.url", "Reached through Troupe Connect and {url}"),
    ("thisComputer.route.lan", "Reached through Troupe Connect and same Wi-Fi"),
    ("thisComputer.tag", "This computer"),
    ("devices.title", "Devices"),
    ("devices.add", "Add a device"),
    ("devices.writes", "Let my devices make changes"),
    ("devices.writes.description", "Prompt agents, run commands and edit files. When off, devices can only watch."),
    ("devices.writes.offCaption", "All devices are view only while this is off."),
    ("devices.writes.adminViewOnly", "Set to view only by your administrator."),
    ("devices.approval", "Require approval for new devices"),
    ("devices.approval.description", "Off: any device signed in to your Troupe Connect account gets full access. On: new devices wait until you approve them here or with `troupe-server devices approve --code`."),
    ("devices.adminOff", "Your administrator turned off remote access."),
    ("devices.request.title", "{device} wants to make changes"),
    ("devices.request.code", "Check that {device} shows {code}."),
    ("devices.request.approve", "Approve"),
    ("devices.request.deny", "Deny"),
    ("devices.thisDevice", "This device"),
    ("devices.joined.signedIn", "Signed in as @{login}"),
    ("devices.joined.paired", "Paired with a code"),
    ("devices.lastSeen", "Last seen {rel}"),
    ("devices.access.viewOnly", "View only"),
    ("devices.access.makeChanges", "Make changes"),
    ("devices.menu.rename", "Rename"),
    ("devices.menu.remove", "Remove"),
    ("devices.remove.confirm", "Remove {device}? It will need to sign in or pair again."),
    ("devices.remove.confirmSelf", "Remove {device}? This is the device you are using. It disconnects now and needs to sign in or pair again from another device."),
    ("devices.legacy.meta", "Old access link"),
    ("devices.legacy.rotate", "Uses the server token. Rotate it to stop this device from joining again."),
    ("devices.remove.confirmLegacy", "Remove {device}? It uses the server token, so it can join again until you rotate that token."),
    ("devices.legacy.pairAgain", "Pair again"),
    ("hosts.needsPairing", "{host} no longer accepts this device's key. Pair again to connect with a new one."),
    ("devices.lower.confirm", "Change this device to View only? You'll lose full control here, including managing devices. Only another device that can make changes can undo this."),
    ("devices.removed.title", "Removed devices ({n})"),
    ("devices.removed.body", "They can't connect. Restore one to let it back in as view only, or delete it."),
    ("devices.removed.tag", "Removed"),
    ("devices.removed.deniedTag", "Denied"),
    ("devices.removed.restore", "Restore"),
    ("devices.removed.delete", "Delete"),
    ("devices.removed.deleteConfirm", "Delete {device}? It disappears from this list and stays blocked. To let it back in, pair it again with a new code."),
    ("devices.empty.title", "No devices yet"),
    ("devices.empty.body", "Sign in with GitHub on your phone at app.usetroupe.dev. It shows up here."),
    ("notice.enrolled.title", "New device signed in"),
    ("notice.enrolled.body", "{device} · {platform}"),
    ("notice.enrolled.revoke", "Revoke"),
    ("notice.enrolled.dismiss", "Dismiss"),
    ("notice.enrolled.revokeFailed", "Couldn't revoke {device}. Remove it in Remote access."),
    ("banner.viewOnly.requested", "View only for now · approve this code on another device to make changes"),
    ("banner.viewOnly.headless", "Or run `troupe-server devices approve --code {code}` on the computer."),
    ("addDevice.title", "Add a device"),
    ("addDevice.github", "Sign in with GitHub on the device"),
    ("addDevice.github.recommended", "Recommended"),
    ("addDevice.github.line", "Sign in as @{login}, then pick {name}."),
    ("addDevice.github.link", "app.usetroupe.dev/c/{hostId}"),
    ("addDevice.github.signedOut", "Sign in with GitHub on this computer first."),
    ("addDevice.github.notReachable", "Turn on Reachable through Troupe Connect first."),
    ("addDevice.github.hint", "Works on any network. No code to type."),
    ("addDevice.pair", "Pair without GitHub"),
    ("addDevice.pair.description", "Scan a single-use code. You approve the device on {name}."),
    ("addDevice.copy", "Copy"),
    ("addDevice.done", "Done"),
    ("computers.title", "Your computers"),
    ("computers.meta", "{n} of {max}"),
    ("computers.lock", "End-to-end encrypted only"),
    ("computers.open", "Open"),
    ("computers.disconnect", "Disconnect from my account"),
    ("computers.join.title", "{server} wants to join your account"),
    ("computers.join.body", "Enter the 6-digit code shown in its terminal."),
    ("computers.join.approve", "Approve"),
    ("computers.empty", "Only this computer so far. To add a server, run `troupe-server connect request --for {login}` on it."),
    ("connection.title", "How devices connect"),
    ("connection.description", "Troupe Connect works everywhere and needs no setup. Use these only if you want a direct address."),
    ("connection.e2ee", "End-to-end encrypted only"),
    ("connection.e2ee.description", "Every connection goes through Troupe Connect's encrypted relay. Web addresses are turned off."),
    ("connection.webAddress", "Web address"),
    ("connection.webAddress.description", "A link that opens {name} in any browser. Devices still pair or sign in before they connect."),
    ("connection.webAddress.off", "Off"),
    ("connection.webAddress.connect", "Troupe Connect address (stays the same)"),
    ("connection.webAddress.quick", "Quick address (changes on restart)"),
    ("connection.webAddress.named", "Cloudflare named tunnel"),
    ("connection.webAddress.custom", "My own HTTPS address"),
    ("connection.webAddress.save", "Save"),
    ("connection.webAddress.copy", "Copy"),
    ("connection.webAddress.restartCaption", "Saving restarts the address. Open devices reconnect."),
    ("connection.lan", "Same Wi-Fi"),
    ("connection.lan.description", "Devices on this network can connect at {lanUrl}."),
    ("connection.lan.descriptionOff", "Let devices on this network connect directly."),
    ("connection.restoreFailed", "The new settings didn't start ({error}), and the previous ones couldn't start again ({restore}). Remote access is off."),
    ("conflict.change", "Change"),
    ("conflict.e2eeWebAddress", "Off while End-to-end encrypted only is on."),
    ("conflict.e2eePair", "Needs Troupe Connect online: End-to-end encrypted only pairs through it. Devices signed in with GitHub don't need this."),
    ("conflict.noRoutePair", "Turn on a web address first."),
    ("conflict.signedOut", "Sign in with GitHub first."),
    ("conflict.adminViewOnly", "Set to view only by your administrator."),
    ("conflict.adminOff", "Your administrator turned off remote access."),
    ("advanced.title", "Advanced"),
    ("advanced.summary", "Your own Troupe Connect server, token sign-in, downloads folder"),
    ("advanced.serverUrl", "Troupe Connect server"),
    ("advanced.serverUrl.description", "Use the hosted service, or your own Troupe Connect server."),
    ("advanced.token", "Sign in with a GitHub token"),
    ("advanced.token.description", "For your own server without a browser sign-in."),
    ("advanced.token.action", "Sign in"),
    ("advanced.workspace", "Downloaded repositories folder"),
    ("advanced.workspace.description", "When a chat starts on a GitHub repository that isn't on {name} yet, Troupe downloads it here."),
    ("advanced.save", "Save"),
    ("about.whoCanConnect", "Who can connect"),
    ("about.whoCanConnect.description", "Devices and access are in Remote access."),
    // Setup flow, popover, first-run card and host picker (React #2859, R2; Rune views: N2).
    ("setup.stepLine", "Step {n} of 3"),
    ("setup.notNow", "Not now"),
    ("setup.signIn.title", "Open {name} from anywhere"),
    ("setup.signIn.body", "Sign in with GitHub so your phone and your other computers can find {name}. Connections are end-to-end encrypted, and GitHub is only used to know it's you."),
    ("setup.signIn.action", "Sign in with GitHub"),
    ("setup.signIn.ownServer", "I run my own server"),
    ("setup.signIn.linking", "Linking {name}…"),
    ("setup.signIn.linkError", "Couldn't link {name}. Try again."),
    ("setup.signIn.limit", "Disconnect one to link {name}, or upgrade to Pro."),
    ("setup.signIn.disconnect", "Disconnect"),
    ("setup.access.title", "What can your devices do?"),
    ("setup.access.name", "Computer name"),
    ("setup.access.changes.description", "Prompt agents, run commands and edit files. You approve each new device once."),
    ("setup.access.viewOnly.description", "Watch chats and terminals, and browse files."),
    ("setup.access.continue", "Continue"),
    ("setup.open.title", "Open {name} on your phone"),
    ("setup.open.step1", "Scan the code, or go to {app}."),
    ("setup.open.step2", "Sign in as @{login}."),
    ("setup.open.step3", "Tap {name}."),
    ("setup.open.waiting", "Waiting for a device…"),
    ("setup.open.connecting", "The code shows once Troupe Connect reaches this computer."),
    ("setup.open.connected", "{device} connected"),
    ("setup.open.approve", "Does {device} show {code}?"),
    ("setup.open.later", "I'll do this later"),
    ("popover.writes.description", "Applies right away."),
    ("popover.settings", "Remote access settings"),
    ("firstRun.phone.title", "Open Troupe from your phone"),
    ("firstRun.phone.body", "Takes a minute. You can do it later in Settings."),
    ("firstRun.phone.setUp", "Set up"),
    ("firstRun.phone.notNow", "Not now"),
    ("picker.title", "Computers"),
    ("picker.thisWindow", "This window"),
    ("direct.title", "Open {name}"),
    ("direct.body", "This page is your Troupe server. Sign in with Troupe Connect to open it, or use its access token below."),
    ("direct.signIn", "Sign in with Troupe Connect"),
    ("direct.signingIn", "Signing in…"),
    ("direct.open", "Open {name}"),
    ("direct.checking", "Checking Troupe Connect…"),
    ("direct.notLinked", "@{login} has no link to this computer. Sign in with the account that linked it, or use its access token."),
    // Remote access redesign (2026-12-18 build contract): one Remote button and popover, setup in
    // two steps, allow-on-join, Add a computer, the web home and Opening. Each slice draws its own.
    ("remote.button", "Remote"),
    ("remote.button.asking", "Remote · {n} asking"),
    ("popover.title", "Remote"),
    ("popover.share.heading", "Share this computer"),
    ("popover.share.off.body", "Open {name} from your phone or another computer. Two steps, about a minute."),
    ("popover.share.off.action", "Set up"),
    ("popover.share.online.title", "{name} is shared"),
    ("popover.share.devices.none", "No devices connected now"),
    ("popover.share.devices.one", "1 device connected now"),
    ("popover.share.devices.many", "{n} devices connected now"),
    ("popover.share.toggle", "Share this computer"),
    ("popover.connectDevice", "Connect a device"),
    ("popover.open.heading", "Open another computer"),
    ("popover.open.thisWindow", "This window"),
    ("popover.open.offline", "Troupe isn't running there"),
    ("popover.open.signedOut", "Sign in during setup and your other computers appear here."),
    ("popover.addComputer", "Add a computer"),
    ("request.line", "{device} wants to join. It should show {code}."),
    ("request.allowFull", "Allow, full control"),
    ("request.allowView", "View only"),
    ("request.deny", "Deny"),
    ("setup.signIn.name", "This computer's name"),
    ("setup.phone.title", "Connect your phone"),
    ("setup.phone.step1", "Point your phone's camera at the code, or open {app}"),
    ("setup.phone.step2", "Sign in as @{login}"),
    ("setup.phone.step3", "Tap {name}"),
    ("setup.phone.waiting", "Waiting for your phone. This updates by itself."),
    ("setup.phone.copyLink", "Copy link"),
    ("setup.phone.later", "I'll do this later"),
    ("approve.title", "{device} wants to open {name}"),
    ("approve.body", "Check that it shows {code}, then choose what it can do."),
    ("approve.full", "Full control"),
    ("approve.full.description", "Prompt agents, run commands and edit files."),
    ("approve.view", "View only"),
    ("approve.view.description", "Watch chats and terminals, browse files."),
    ("approve.allow", "Allow"),
    ("approve.deny", "Deny"),
    ("approve.done.title", "{device} is connected"),
    ("approve.done.bodyFull", "It can open {name} whenever Troupe runs here, with full control. Change that or remove it any time in Remote access settings."),
    ("approve.done.bodyView", "It can open {name} whenever Troupe runs here, view only. Change that or remove it any time in Remote access settings."),
    ("approve.done.action", "Done"),
    ("approve.done.another", "Connect another device"),
    ("addComputer.title", "Add a computer"),
    ("addComputer.body", "Open it from here like {name}."),
    ("addComputer.spots", "Free plan: {left} of {max} spots left."),
    ("addComputer.tab.screen", "It has a screen"),
    ("addComputer.tab.server", "It's a server"),
    ("addComputer.tab.link", "I have a link"),
    ("addComputer.screen.step1", "Install Troupe on it."),
    ("addComputer.screen.download", "Download"),
    ("addComputer.screen.step2", "Sign in with GitHub as @{login} when it asks."),
    ("addComputer.screen.step3", "That's all. It appears in Your computers."),
    ("addComputer.screen.watching", "Watching @{login} for a new computer…"),
    ("addComputer.server.step1", "On the server, run"),
    ("addComputer.server.command", "troupe-server connect request --for {login}"),
    ("addComputer.server.step2", "Type the 6-digit code it prints"),
    ("addComputer.server.approve", "Approve"),
    ("addComputer.server.joined", "{server} joined your account and is online."),
    ("addComputer.link.label", "Someone gave you a pairing link, or a computer runs without Troupe Connect? Paste its link."),
    ("addComputer.link.connect", "Connect"),
    ("addComputer.link.note", "The computer's owner approves this browser before it can do anything."),
    ("addComputer.copy", "Copy"),
    ("addComputer.close", "Close"),
    ("home.title", "Your computers"),
    ("home.body", "Every computer you sign in to Troupe on shows up here."),
    ("home.open", "Open"),
    ("home.offline.line", "Offline · last seen {rel}"),
    ("home.offline.why", "Troupe isn't running on {name}. Start it there and Open comes back here."),
    ("home.online.line", "Online · {n} projects"),
    ("home.plan", "Free plan · {n} of {max} computers · phones and browsers don't count"),
    ("home.ownServer", "Using your own Troupe Connect server?"),
    ("home.menu.more", "More for {name}"),
    ("home.menu.disconnect", "Disconnect from my account"),
    ("opening.title", "Opening {name}"),
    ("opening.reached", "Reached {name} through your Troupe account"),
    ("opening.allowed", "This device is allowed"),
    ("opening.loading", "Loading projects and chats"),
    ("opening.waiting.title", "{name} needs to allow this device"),
    ("opening.waiting.body", "On {name}, a box asks to allow {device}. Check it shows this code, then choose Allow."),
    ("opening.waiting.status", "Waiting for {name}…"),
    ("opening.back", "Back to your computers"),
    ("hero.shared.body", "Your devices open it at {app}. New devices ask you first."),
    ("devices.active", "{n} active"),
    ("devices.ask", "Ask before a new device joins"),
    ("devices.ask.description", "You pick Full control or View only when you allow it. Signing in with your GitHub isn't enough on its own."),
    ("devices.stale", "{n} devices not seen in 30 days"),
    ("devices.stale.show", "Show"),
    ("devices.stale.removeAll", "Remove all {n}"),
    ("devices.legacyGroup.title", "{n} devices still use an old access link"),
    ("devices.legacyGroup.body", "They can join again until you rotate the server token. Devices you approved stay connected."),
    ("devices.legacyGroup.action", "Rotate token"),
    ("devices.history", "History: {n} removed devices"),
    ("advanced.connection.note", "Troupe Connect works everywhere with no setup. Change these only for a direct address, a private network or your own server."),
    ("status.offline.title", "{name} is offline"),
    ("status.offline.body", "Troupe isn't running on {name}. Start it there."),
    ("status.limit.action", "Remove one, or go Pro"),
    ("status.adminOff.action", "Ask your admin"),
];

/// The string for `key`. Panics on an unknown key: a typo is a bug, caught by any test that
/// draws the row.
#[must_use]
pub fn copy(key: &str) -> &'static str {
    REMOTE_ACCESS_COPY
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .unwrap_or_else(|| panic!("remote access copy has no key {key}"))
}

/// [`copy`] with its `{placeholder}`s filled from `vars`; unknown placeholders stay as written
/// (`fillCopy`).
#[must_use]
pub fn fill(key: &str, vars: &[(&str, &str)]) -> String {
    fill_text(copy(key), vars)
}

/// Fill `{placeholder}`s in any string.
#[must_use]
pub fn fill_text(text: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let name_end = after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        match name_end {
            Some(end) if end > 0 && after[end..].starts_with('}') => {
                let name = &after[..end];
                match vars.iter().find(|(k, _)| *k == name) {
                    Some((_, value)) => out.push_str(value),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// One status word per computer (`RemoteAccessStatus`). The route is never part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Online,
    Connecting,
    Offline,
    NotSetUp,
    NeedsYou,
    LinkLost,
    Off,
}

/// The lamp per `docs/design/status.md` (`RemoteAccessLamp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lamp {
    Connection,
    Spinner,
    Muted,
    Warning,
    None,
}

/// `RemoteAccessStatusInput`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatusInput {
    /// The computer this client runs on.
    pub is_this_computer: bool,
    /// The administrator policy turned remote access off on this host.
    pub admin_off: bool,
    /// Linked to a Troupe Connect account.
    pub linked: bool,
    /// Reachable through at least one route (relay, web address or LAN).
    pub online: bool,
    /// A web address or LAN listener is configured on this host.
    pub direct_route: bool,
    /// Session expired, computer limit reached, or a device waits for approval.
    pub needs_you: bool,
    /// Linked, but Troupe Connect no longer has a record of the host.
    pub link_lost: bool,
}

/// `remoteAccessStatus`: the one status function every surface uses.
#[must_use]
pub const fn remote_access_status(host: StatusInput) -> Status {
    if host.admin_off {
        Status::Off
    } else if host.link_lost {
        Status::LinkLost
    } else if host.needs_you {
        Status::NeedsYou
    } else if host.online {
        Status::Online
    } else if !host.is_this_computer {
        Status::Offline
    } else if !host.linked && !host.direct_route {
        Status::NotSetUp
    } else {
        Status::Connecting
    }
}

impl Status {
    /// `REMOTE_ACCESS_STATUS_WORD`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Status::Online => "Online",
            Status::Connecting => "Connecting",
            Status::Offline => "Offline",
            Status::NotSetUp => "Not set up",
            Status::NeedsYou => "Needs you",
            Status::LinkLost => "Link lost",
            Status::Off => "Off",
        }
    }

    /// `REMOTE_ACCESS_STATUS_LAMP`.
    #[must_use]
    pub const fn lamp(self) -> Lamp {
        match self {
            Status::Online => Lamp::Connection,
            Status::Connecting => Lamp::Spinner,
            Status::Offline | Status::Off => Lamp::Muted,
            Status::NotSetUp => Lamp::None,
            Status::NeedsYou | Status::LinkLost => Lamp::Warning,
        }
    }

    /// The wire name the shared vectors use (`'not_set_up'`).
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Status::Online => "online",
            Status::Connecting => "connecting",
            Status::Offline => "offline",
            Status::NotSetUp => "not_set_up",
            Status::NeedsYou => "needs_you",
            Status::LinkLost => "link_lost",
            Status::Off => "off",
        }
    }
}

impl Lamp {
    /// The wire name the shared vectors use.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Lamp::Connection => "connection",
            Lamp::Spinner => "spinner",
            Lamp::Muted => "muted",
            Lamp::Warning => "warning",
            Lamp::None => "none",
        }
    }
}

/// What the status card knows about this computer (spec section 2.3, Section 1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardInput {
    /// The administrator turned remote access off.
    pub admin_off: bool,
    /// Signed in to Troupe Connect on this client.
    pub signed_in: bool,
    /// This computer is linked to an account.
    pub linked: bool,
    /// The relay is up for this computer.
    pub relay_connected: bool,
    /// Linked, but Troupe Connect no longer has a record of this computer.
    pub link_lost: bool,
    /// The account is at its computer limit and this computer could not link: `(n, max)`.
    pub limit: Option<(u32, u32)>,
    /// Whether devices may make changes ([`effective_writes`]); `None` while unknown.
    pub writes: Option<bool>,
    /// The running web address, when one is up.
    pub web_url: Option<String>,
}

/// The status card's state: one sentence and the one next action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Card {
    NotSetUp,
    Connecting,
    /// Online, and whether devices may make changes is not known yet.
    Online,
    OnlineViewOnly,
    OnlineChanges,
    OnlineWebOnly { url: String },
    SignedOut,
    LinkLost,
    Limit { n: u32, max: u32 },
    AdminOff,
}

/// The status card state for `input`, most urgent first.
#[must_use]
pub fn status_card(input: &CardInput) -> Card {
    if input.admin_off {
        return Card::AdminOff;
    }
    if input.linked && !input.signed_in {
        return Card::SignedOut;
    }
    if input.linked && input.link_lost {
        return Card::LinkLost;
    }
    if let Some((n, max)) = input.limit
        && !input.linked
    {
        return Card::Limit { n, max };
    }
    if input.linked && input.relay_connected {
        return match input.writes {
            None => Card::Online,
            Some(true) => Card::OnlineChanges,
            Some(false) => Card::OnlineViewOnly,
        };
    }
    if input.linked {
        return Card::Connecting;
    }
    match &input.web_url {
        Some(url) => Card::OnlineWebOnly { url: url.clone() },
        None => Card::NotSetUp,
    }
}

impl Card {
    /// The card's lamp; `Lamp::Spinner` while connecting.
    #[must_use]
    pub const fn lamp(&self) -> Lamp {
        match self {
            Card::NotSetUp => Lamp::None,
            Card::Connecting => Lamp::Spinner,
            Card::Online | Card::OnlineViewOnly | Card::OnlineChanges | Card::OnlineWebOnly { .. } => Lamp::Connection,
            Card::SignedOut | Card::LinkLost | Card::Limit { .. } => Lamp::Warning,
            Card::AdminOff => Lamp::Muted,
        }
    }

    /// The card's title, filled with this computer's `name`.
    #[must_use]
    pub fn title(&self, name: &str) -> String {
        let key = match self {
            Card::NotSetUp => "status.notSetUp.title",
            Card::Connecting => "status.connecting.title",
            Card::Online | Card::OnlineViewOnly | Card::OnlineChanges | Card::OnlineWebOnly { .. } => {
                "status.online.title"
            }
            Card::SignedOut => "status.signedOut.title",
            Card::LinkLost => "status.linkLost.title",
            Card::Limit { .. } => "status.limit.title",
            Card::AdminOff => "status.adminOff.title",
        };
        let (n, max) = match self {
            Card::Limit { n, max } => (n.to_string(), max.to_string()),
            _ => (String::new(), String::new()),
        };
        fill(key, &[("name", name), ("n", &n), ("max", &max)])
    }

    /// The card's body line.
    #[must_use]
    pub fn body(&self) -> String {
        match self {
            Card::NotSetUp => copy("status.notSetUp.body").to_owned(),
            Card::Connecting => copy("status.connecting.body").to_owned(),
            Card::Online => copy("status.online.body").to_owned(),
            Card::OnlineViewOnly => copy("status.onlineViewOnly.body").to_owned(),
            Card::OnlineChanges => copy("status.onlineChanges.body").to_owned(),
            Card::OnlineWebOnly { url } => fill("status.onlineWebOnly.body", &[("url", url)]),
            Card::SignedOut => copy("status.signedOut.body").to_owned(),
            Card::LinkLost => copy("status.linkLost.body").to_owned(),
            Card::Limit { n, max } => {
                fill("status.limit.body", &[("n", &n.to_string()), ("max", &max.to_string())])
            }
            Card::AdminOff => copy("status.adminOff.body").to_owned(),
        }
    }
}

/// Whether devices may make changes: the one value the status card, the "Let my devices make
/// changes" switch and every device row show (React `effectiveHostWrites`). The host's setting
/// already includes `--allow-remote-writes` and a saved choice that overrides it; administrator
/// policy caps it. `None` while either is unknown.
#[must_use]
pub fn effective_writes(policy: RemotePolicy, host_writes: Option<bool>) -> Option<bool> {
    match policy {
        RemotePolicy::Off | RemotePolicy::ViewOnly => Some(false),
        RemotePolicy::Unrestricted => host_writes,
        RemotePolicy::Unresolved => None,
    }
}

/// The access a device row shows: Make changes only while the host allows it
/// (React `shownDeviceAccess`).
#[must_use]
pub fn shown_device_access(access: DeviceAccess, writes: Option<bool>) -> DeviceAccess {
    if writes == Some(true) { access } else { DeviceAccess::ViewOnly }
}

/// The meta line's "how it joined" part (`devices.joined.*`): signed in through Troupe
/// Connect as `login`, or paired with a code.
#[must_use]
pub fn joined_label(via_connect: bool, login: Option<&str>) -> String {
    match (via_connect, login) {
        (true, Some(login)) => fill("devices.joined.signedIn", &[("login", login)]),
        _ => copy("devices.joined.paired").to_owned(),
    }
}

/// Your computers' order: this computer first, then online A-Z, then offline A-Z. Returns
/// indexes into `hosts` as `(is_this, online, name)`.
#[must_use]
pub fn computer_order(hosts: &[(bool, bool, &str)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..hosts.len()).collect();
    order.sort_by(|&a, &b| {
        let (ta, oa, na) = hosts[a];
        let (tb, ob, nb) = hosts[b];
        tb.cmp(&ta).then(ob.cmp(&oa)).then_with(|| na.to_lowercase().cmp(&nb.to_lowercase()))
    });
    order
}

#[cfg(test)]
#[path = "remote_access_tests.rs"]
mod tests;
