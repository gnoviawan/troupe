/**
 * Settings > App > Remote access: every user-visible string (#2840 spec
 * section 2.3, 4 and 8).
 *
 * The Rune client mirrors this table string for string in
 * `apps/rune/crates/model/src/remote_access.rs` as
 *
 *     pub const REMOTE_ACCESS_COPY: &[(&str, &str)] = &[
 *         ("page.title", "Remote access"),
 *         ...
 *     ];
 *
 * with the same keys, in any order. `parity-checklist.test.ts` compares the two
 * once that file exists. Keep keys and strings stable: change both clients in
 * one stack.
 *
 * Placeholders are `{name}` (this computer's one name), `{login}` (GitHub
 * login without `@`), `{url}`, `{lanUrl}`, `{n}`, `{max}`, `{device}`,
 * `{code}`, `{platform}`, `{rel}`, `{server}`, `{hostId}` and `{app}` (the
 * Troupe Connect app address without its scheme). Fill them with
 * {@link fillCopy}. A `{code}` is rendered bold by the client.
 */

export const REMOTE_ACCESS_PAGE_ID = 'remote-access'
/** The retired page id. It stays an alias so old links and search hits work. */
export const REMOTE_ACCESS_ALIAS_PAGE_ID = 'troupe-connect'

/** Row anchors, the same in both clients (spec section 7). */
export const REMOTE_ACCESS_ANCHORS = {
  status: 'remote-access-status',
  account: 'remote-access-account',
  thisComputer: 'remote-access-this-computer',
  name: 'remote-access-name',
  reachable: 'remote-access-reachable',
  devices: 'remote-access-devices',
  deviceWrites: 'remote-access-device-writes',
  deviceApproval: 'remote-access-device-approval',
  addDevice: 'remote-access-add-device',
  computers: 'remote-access-computers',
  connection: 'remote-access-connection',
  e2eeOnly: 'remote-access-e2ee-only',
  webAddress: 'remote-access-web-address',
  lan: 'remote-access-lan',
  advanced: 'remote-access-advanced',
  serverUrl: 'remote-access-server-url',
  tokenSignIn: 'remote-access-token-sign-in',
  workspaceFolder: 'remote-access-workspace-folder'
} as const

/** The old Troupe Connect anchors and where they now live. */
export const TROUPE_CONNECT_ANCHOR_ALIASES: Record<string, string> = {
  'troupe-connect-account': REMOTE_ACCESS_ANCHORS.account,
  'troupe-connect-this-computer': REMOTE_ACCESS_ANCHORS.thisComputer,
  'troupe-connect-fleet': REMOTE_ACCESS_ANCHORS.computers,
  'troupe-connect-e2ee-only': REMOTE_ACCESS_ANCHORS.e2eeOnly,
  'troupe-connect-workspace-folder': REMOTE_ACCESS_ANCHORS.workspaceFolder,
  'troupe-connect-server-url': REMOTE_ACCESS_ANCHORS.serverUrl,
  'troupe-connect-allow-full-control': REMOTE_ACCESS_ANCHORS.deviceWrites
}

export const REMOTE_ACCESS_COPY = {
  // Page
  'page.title': 'Remote access',
  'page.description':
    'Open this computer from your phone or another computer, and choose what those devices can do.',

  // Section 1: status card
  'status.notSetUp.title': 'Remote access is off',
  'status.notSetUp.body': 'Set it up once, then open this computer from any phone or browser.',
  'status.notSetUp.action': 'Set up remote access',
  'status.connecting.title': 'Connecting {name}…',
  'status.connecting.body': 'This takes a few seconds.',
  'status.online.title': '{name} is online',
  'status.online.body': 'Your devices can open it at app.usetroupe.dev.',
  'status.onlineViewOnly.body':
    'Your devices can open it at app.usetroupe.dev. They can only view.',
  'status.onlineViewOnly.link': 'Let devices make changes',
  'status.onlineChanges.body': 'Your devices can open it at app.usetroupe.dev and make changes.',
  'status.onlineWebOnly.body': 'Devices you pair can open it at {url}.',
  'status.openOnAnotherDevice': 'Open on another device',
  'status.signedOut.title': 'Sign in again to keep {name} online',
  'status.signedOut.body': 'Your Troupe Connect session ended.',
  'status.signedOut.action': 'Sign in with GitHub',
  'status.limit.title': "{name} isn't linked",
  'status.limit.body':
    "You've linked {n} of {max} computers. Disconnect one below or upgrade to Pro.",
  'status.limit.link': 'Show my computers',
  'status.linkLost.title': "Troupe Connect lost {name}'s link",
  'status.linkLost.body':
    'Your devices cannot reach it through Troupe Connect until you link it again.',
  'status.linkLost.action': 'Link again',
  'status.adminOff.title': 'Remote access is turned off',
  'status.adminOff.body': 'Your administrator turned it off on this computer.',

  // Section 2: Account
  'account.title': 'Account',
  'account.description':
    'Troupe Connect uses your GitHub account to find your computers. Nothing else is shared.',
  'account.signIn': 'Sign in with GitHub',
  'account.signIn.description': "Free for up to {max} computers. Phones and browsers don't count.",
  'account.signingIn': 'Finish signing in in your browser…',
  'account.cancel': 'Cancel',
  'account.continueToGithub': 'Continue to GitHub',
  'account.login': '@{login}',
  'account.signOut': 'Sign out',
  'account.error': "Couldn't sign in. Try again.",
  'account.tryAgain': 'Try again',

  // Section 3: This computer
  'thisComputer.title': 'This computer',
  'thisComputer.name': 'Name',
  'thisComputer.name.description': 'Shown on your other devices and in the computer picker.',
  'thisComputer.save': 'Save',
  'thisComputer.reachable': 'Reachable through Troupe Connect',
  'thisComputer.reachable.on': 'Your signed-in devices can open {name} while Troupe is running.',
  'thisComputer.reachable.signedOut': 'Sign in with GitHub first.',
  'thisComputer.reachable.signIn': 'Sign in',
  'thisComputer.reachable.limit':
    "You've linked {n} of {max} computers. Disconnect one under Your computers, or upgrade to Pro.",
  'thisComputer.route.connect': 'Reached through Troupe Connect',
  'thisComputer.route.url': 'Reached through Troupe Connect and {url}',
  'thisComputer.route.lan': 'Reached through Troupe Connect and same Wi-Fi',
  'thisComputer.tag': 'This computer',

  // Section 4: Devices
  'devices.title': 'Devices',
  'devices.add': 'Add a device',
  'devices.writes': 'Let my devices make changes',
  'devices.writes.description':
    'Prompt agents, run commands and edit files. When off, devices can only watch.',
  'devices.writes.offCaption': 'All devices are view only while this is off.',
  'devices.writes.adminViewOnly': 'Set to view only by your administrator.',
  'devices.approval': 'Require approval for new devices',
  'devices.approval.description':
    'Off: any device signed in to your Troupe Connect account gets full access. On: new devices wait until you approve them here or with `troupe-server devices approve --code`.',
  'devices.adminOff': 'Your administrator turned off remote access.',
  'devices.request.title': '{device} wants to make changes',
  'devices.request.code': 'Check that {device} shows {code}.',
  'devices.request.approve': 'Approve',
  'devices.request.deny': 'Deny',
  'devices.thisDevice': 'This device',
  'devices.joined.signedIn': 'Signed in as @{login}',
  'devices.joined.paired': 'Paired with a code',
  'devices.lastSeen': 'Last seen {rel}',
  'devices.access.viewOnly': 'View only',
  'devices.access.makeChanges': 'Make changes',
  'devices.menu.rename': 'Rename',
  'devices.menu.remove': 'Remove',
  'devices.remove.confirm': 'Remove {device}? It will need to sign in or pair again.',
  'devices.remove.confirmSelf':
    'Remove {device}? This is the device you are using. It disconnects now and needs to sign in or pair again from another device.',
  'devices.legacy.meta': 'Old access link',
  'devices.legacy.rotate':
    'Uses the server token. Rotate it to stop this device from joining again.',
  'devices.remove.confirmLegacy':
    'Remove {device}? It uses the server token, so it can join again until you rotate that token.',
  'devices.legacy.pairAgain': 'Pair again',
  'hosts.needsPairing':
    "{host} no longer accepts this device's key. Pair again to connect with a new one.",
  'devices.lower.confirm':
    "Change this device to View only? You'll lose full control here, including managing devices. Only another device that can make changes can undo this.",
  'devices.removed.title': 'Removed devices ({n})',
  'devices.removed.body':
    "They can't connect. Restore one to let it back in as view only, or delete it.",
  'devices.removed.tag': 'Removed',
  'devices.removed.deniedTag': 'Denied',
  'devices.removed.restore': 'Restore',
  'devices.removed.delete': 'Delete',
  'devices.removed.deleteConfirm':
    'Delete {device}? It disappears from this list and stays blocked. To let it back in, pair it again with a new code.',
  'devices.empty.title': 'No devices yet',
  'devices.empty.body': 'Sign in with GitHub on your phone at app.usetroupe.dev. It shows up here.',

  // The notice a manager sees when a device signs in (`device.enrolled`)
  'notice.enrolled.title': 'New device signed in',
  'notice.enrolled.body': '{device} · {platform}',
  'notice.enrolled.revoke': 'Revoke',
  'notice.enrolled.dismiss': 'Dismiss',
  'notice.enrolled.revokeFailed': "Couldn't revoke {device}. Remove it in Remote access.",

  // The view-only device's own banner while its request to make changes is open
  'banner.viewOnly.requested':
    'View only for now · approve this code on another device to make changes',
  'banner.viewOnly.headless':
    'Or run `troupe-server devices approve --code {code}` on the computer.',

  // Add a device sheet
  'addDevice.title': 'Add a device',
  'addDevice.github': 'Sign in with GitHub on the device',
  'addDevice.github.recommended': 'Recommended',
  'addDevice.github.line': 'Sign in as @{login}, then pick {name}.',
  'addDevice.github.link': 'app.usetroupe.dev/c/{hostId}',
  'addDevice.github.signedOut': 'Sign in with GitHub on this computer first.',
  'addDevice.github.notReachable': 'Turn on Reachable through Troupe Connect first.',
  'addDevice.github.hint': 'Works on any network. No code to type.',
  'addDevice.pair': 'Pair without GitHub',
  'addDevice.pair.description': 'Scan a single-use code. You approve the device on {name}.',
  'addDevice.copy': 'Copy',
  'addDevice.done': 'Done',

  // Section 5: Your computers
  'computers.title': 'Your computers',
  'computers.meta': '{n} of {max}',
  'computers.lock': 'End-to-end encrypted only',
  'computers.open': 'Open',
  'computers.disconnect': 'Disconnect from my account',
  'computers.join.title': '{server} wants to join your account',
  'computers.join.body': 'Enter the 6-digit code shown in its terminal.',
  'computers.join.approve': 'Approve',
  'computers.empty':
    'Only this computer so far. To add a server, run `troupe-server connect request --for {login}` on it.',

  // Section 6: How devices connect
  'connection.title': 'How devices connect',
  'connection.description':
    'Troupe Connect works everywhere and needs no setup. Use these only if you want a direct address.',
  'connection.e2ee': 'End-to-end encrypted only',
  'connection.e2ee.description':
    "Every connection goes through Troupe Connect's encrypted relay. Web addresses are turned off.",
  'connection.webAddress': 'Web address',
  'connection.webAddress.description':
    'A link that opens {name} in any browser. Devices still pair or sign in before they connect.',
  'connection.webAddress.off': 'Off',
  'connection.webAddress.connect': 'Troupe Connect address (stays the same)',
  'connection.webAddress.quick': 'Quick address (changes on restart)',
  'connection.webAddress.named': 'Cloudflare named tunnel',
  'connection.webAddress.custom': 'My own HTTPS address',
  'connection.webAddress.save': 'Save',
  'connection.webAddress.copy': 'Copy',
  'connection.webAddress.restartCaption': 'Saving restarts the address. Open devices reconnect.',
  'connection.lan': 'Same Wi-Fi',
  'connection.lan.description': 'Devices on this network can connect at {lanUrl}.',
  'connection.lan.descriptionOff': 'Let devices on this network connect directly.',
  'connection.restoreFailed':
    "The new settings didn't start ({error}), and the previous ones couldn't start again ({restore}). Remote access is off.",

  // Section 4 of the spec: conflicts shown in place
  'conflict.change': 'Change',
  'conflict.e2eeWebAddress': 'Off while End-to-end encrypted only is on.',
  'conflict.e2eePair':
    "Needs Troupe Connect online: End-to-end encrypted only pairs through it. Devices signed in with GitHub don't need this.",
  'conflict.noRoutePair': 'Turn on a web address first.',
  'conflict.signedOut': 'Sign in with GitHub first.',
  'conflict.adminViewOnly': 'Set to view only by your administrator.',
  'conflict.adminOff': 'Your administrator turned off remote access.',

  // Section 7: Advanced
  'advanced.title': 'Advanced',
  'advanced.summary': 'Your own Troupe Connect server, token sign-in, downloads folder',
  'advanced.serverUrl': 'Troupe Connect server',
  'advanced.serverUrl.description': 'Use the hosted service, or your own Troupe Connect server.',
  'advanced.token': 'Sign in with a GitHub token',
  'advanced.token.description': 'For your own server without a browser sign-in.',
  'advanced.token.action': 'Sign in',
  'advanced.workspace': 'Downloaded repositories folder',
  'advanced.workspace.description':
    "When a chat starts on a GitHub repository that isn't on {name} yet, Troupe downloads it here.",
  'advanced.save': 'Save',

  // Spec section 8: the link row left in About > Server (web)
  'about.whoCanConnect': 'Who can connect',
  'about.whoCanConnect.description': 'Devices and access are in Remote access.',

  // Spec section 3.2: the guided flow "Set up remote access" (a modal)
  'setup.stepLine': 'Step {n} of 3',
  'setup.notNow': 'Not now',
  'setup.signIn.title': 'Open {name} from anywhere',
  'setup.signIn.body':
    'Sign in with GitHub to reach this computer from your phone or another computer. Traffic between them is end-to-end encrypted.',
  'setup.signIn.action': 'Sign in with GitHub',
  'setup.signIn.ownServer': 'I run my own Troupe Connect server',
  'setup.signIn.linking': 'Linking {name}…',
  'setup.signIn.linkError': "Couldn't link {name}. Try again.",
  'setup.signIn.limit': 'Disconnect one to link {name}, or upgrade to Pro.',
  'setup.signIn.disconnect': 'Disconnect',
  'setup.access.title': 'What can your devices do?',
  'setup.access.name': 'Computer name',
  'setup.access.changes.description':
    'Prompt agents, run commands and edit files. You approve each new device once.',
  'setup.access.viewOnly.description': 'Watch chats and terminals, and browse files.',
  'setup.access.continue': 'Continue',
  'setup.open.title': 'Open {name} on your phone',
  'setup.open.step1': 'Scan the code, or go to {app}.',
  'setup.open.step2': 'Sign in as @{login}.',
  'setup.open.step3': 'Tap {name}.',
  'setup.open.waiting': 'Waiting for a device…',
  'setup.open.connecting': 'The code shows once Troupe Connect reaches this computer.',
  'setup.open.connected': '{device} connected',
  'setup.open.approve': 'Does {device} show {code}?',
  'setup.open.later': "I'll do this later",

  // Spec section 7: the compact tool-strip popover (React desktop)
  'popover.writes.description': 'Applies right away.',
  'popover.settings': 'Remote access settings',

  // Spec section 3.1: the last first-run card (replaces the writes switch)
  'firstRun.phone.title': 'Open Troupe from your phone',
  'firstRun.phone.body': 'Takes a minute. You can do it later in Settings.',
  'firstRun.phone.setUp': 'Set up',
  'firstRun.phone.notNow': 'Not now',

  // Spec section 6: the host picker
  'picker.title': 'Computers',
  'picker.thisWindow': 'This window',
  'direct.title': 'Open {name}',
  'direct.body':
    'This page is your Troupe server. Sign in with Troupe Connect to open it, or use its access token below.',
  'direct.signIn': 'Sign in with Troupe Connect',
  'direct.signingIn': 'Signing in…',
  'direct.open': 'Open {name}',
  'direct.checking': 'Checking Troupe Connect…',
  'direct.notLinked':
    '@{login} has no link to this computer. Sign in with the account that linked it, or use its access token.'
} as const

export type RemoteAccessCopyKey = keyof typeof REMOTE_ACCESS_COPY

/** Fill `{placeholder}`s in a copy string. Unknown placeholders stay as written. */
export function fillCopy(
  key: RemoteAccessCopyKey,
  vars: Record<string, string | number> = {}
): string {
  return REMOTE_ACCESS_COPY[key].replace(/\{(\w+)\}/g, (whole, name: string) =>
    name in vars ? String(vars[name]) : whole
  )
}
