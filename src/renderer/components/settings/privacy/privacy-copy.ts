import type { AcquisitionSource } from '@shared/types/telemetry.types'

export const NEVER_IN_PING_OR_USAGE =
  'The anonymous ping and usage stats never contain your code, prompts, file paths or project names.'
export const PING =
  'Version, OS, processor type, release channel and app type, once a day, with a new random ID each time, so pings cannot be linked.'
export const ERROR_REPORTS =
  'Crashes, app errors, agent failures and failed saves or updates. A report carries the install ID, so it can be linked to your usage stats. It also carries an error message and a stack trace. Troupe replaces your home folder, paths, emails and tokens first, but text it does not recognise, such as a name, a key or part of a file, can still get through.'
export const OFF_SWITCHES = 'DO_NOT_TRACK=1, TROUPE_TELEMETRY=off or a CI run turns everything off.'

export const PRIVACY_COPY = {
  'docs.url': 'https://usetroupe.dev/docs/telemetry',
  'docs.link': 'Read what we collect',
  'neverSent.label': 'Never in the ping or usage stats',
  'neverSent.items': 'Code|Prompts|File paths|Project names|Your name or email',
  'answers.usage.label': 'Share usage stats',
  'answers.usage.description':
    'Which features, agents and models you use, how much, and the days you use it. Tied to a random install ID. If this computer is linked to Troupe Connect, one event ties that ID to a keyed hash of your account.',
  'answers.errors.label': 'Send error reports',
  'answers.errors.description': ERROR_REPORTS,
  'onboarding.title': 'Help make Troupe better',
  'onboarding.body':
    'Choose what this computer shares with the Troupe team. You can change it any time in Settings, Privacy.',
  'acquisition.label': 'How did you hear about Troupe?',
  'acquisition.description': 'Optional. Sent once with your usage stats.',
  'acquisition.placeholder': 'Choose one',
  'onboarding.ping': 'Troupe also sends an anonymous ping.',
  'notice.title': 'Troupe now shares usage stats',
  'notice.body':
    'Which features and agents you use, tied to a random install ID. Never your code, prompts or file paths.',
  'notice.settings': 'Privacy settings',
  'notice.gotIt': 'Got it',
  'page.title': 'Privacy',
  'page.description': `What this host sends to the Troupe team. ${NEVER_IN_PING_OR_USAGE}`,
  'sharing.title': 'Sharing',
  'sharing.description': 'Applies to this host and every device paired with it.',
  'anonymous.label': 'Anonymous daily ping',
  'anonymous.description': PING,
  'usage.label': 'Usage stats',
  'usage.description':
    'Which features, agents and models you use, how many turns and tokens, how long the app and your chats take to open, the days you use it, and where you heard about Troupe if you answer that question during setup. Tied to the install ID below. If this computer is linked to Troupe Connect, one event ties that ID to a keyed hash of your account.',
  'errors.label': 'Error reports',
  'errors.description': ERROR_REPORTS,
  'install.title': 'This install',
  'install.description': 'A random ID made on this host. It is not your host ID.',
  'install.label': 'Install ID',
  'install.reset': 'Reset ID',
  'footnote.before': 'Set',
  'footnote.or': 'or',
  'footnote.after': 'to turn everything off on this host.',
  'off.word': 'Off',
  'off.before': 'Nothing is sent.',
  'off.env': 'is set where this host runs. Remove it to use the switches below.',
  'off.ci': 'is set, so this host counts as a CI run. Telemetry stays off in CI.',
  'off.config': 'is false in server-config.json. Remove it to use the switches below.',
  'wizard.title': 'Privacy',
  'wizard.body': `${NEVER_IN_PING_OR_USAGE} Anonymous daily ping. ${PING} ${OFF_SWITCHES}`,
  'error.load': 'Could not read the privacy settings of this host.',
  'error.save': 'Could not save the change. Try again.',
  'error.continueUnsaved': 'Continue without saving',
  viewOnly: 'View only on this device. The host owner changes what this host shares.'
} as const

export const ACQUISITION_OPTIONS: readonly { value: AcquisitionSource | 'none'; label: string }[] =
  [
    { value: 'github', label: 'GitHub' },
    { value: 'x', label: 'X or Twitter' },
    { value: 'youtube', label: 'YouTube' },
    { value: 'friend', label: 'A friend' },
    { value: 'search', label: 'Search' },
    { value: 'newsletter', label: 'A newsletter' },
    { value: 'other', label: 'Other' },
    { value: 'none', label: 'Prefer not to say' }
  ]

export type PrivacyCopyKey = keyof typeof PRIVACY_COPY

export const NEVER_SENT: readonly string[] = PRIVACY_COPY['neverSent.items'].split('|')

export const PRIVACY_ANCHORS = {
  anonymous: 'telemetry-anonymous',
  usage: 'telemetry-usage',
  errors: 'telemetry-errors',
  installId: 'telemetry-install-id'
} as const

export const PRIVACY_PAGE_ID = 'privacy'
