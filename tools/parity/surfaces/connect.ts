/**
 * Your computers, the web home (build contract 2026-12-18 slice D): the page a
 * browser signed in to Troupe Connect lands on, and Opening {name} after Open.
 * Both run on the Connect fixture (`connect-fixture.ts`): React from its
 * hosted build (pass it as the reference's dist), Rune on the token screen it
 * reaches without a server token.
 *
 *   VITE_TROUPE_HOSTED_WEB=1 bun run build:web -- --outDir dist-web-hosted
 *   bun run parity:matrix --only connect.home,connect.home-account,connect.opening \
 *     --client rune-web --against react --against-dist dist-web-hosted
 */

import type { Surface } from '../types'
import { click, label, press, see, step } from './dsl'

const HOME_READY = { hash: '', ready: 'Your computers' }
const LOBBY = 'components/settings/troupe-connect/HostedFleetLobby.tsx'

export const CONNECT: Surface[] = [
  {
    id: 'connect.home',
    area: 'remote',
    title: 'Your computers (the web home)',
    source: { overlay: [LOBBY] },
    connect: true,
    start: HOME_READY,
    steps: [
      step(
        'a-home',
        [],
        see(
          'Your computers',
          'Every computer you sign in to Troupe on shows up here.',
          'contabo',
          'Online · 8 projects',
          'HOME',
          'Offline · last seen 10m ago',
          "Troupe isn't running on HOME. Start it there and Open comes back here.",
          "Free plan · 2 of 3 computers · phones and browsers don't count",
          'Using your own Troupe Connect server?'
        )
      ),
      step('b-row-menu', [click(label('More for HOME'))], see('Disconnect from my account')),
      step(
        'c-add-computer',
        [press('escape'), click(label('Add a computer'))],
        see('It has a screen', "It's a server", 'I have a link', 'Install Troupe on it.')
      ),
      step(
        'd-own-server',
        [click(label('Using your own Troupe Connect server?'))],
        see('Troupe Connect server', 'Save')
      )
    ]
  },
  {
    id: 'connect.home-account',
    area: 'remote',
    title: 'Your computers: the account menu',
    source: { overlay: [LOBBY] },
    connect: true,
    start: HOME_READY,
    steps: [step('a-account-menu', [click(label('@octo'))], see('Sign out'))]
  },
  {
    id: 'connect.opening',
    area: 'remote',
    title: 'Opening a computer from Your computers',
    source: { overlay: ['layouts/workspace-layout/OpeningScreen.tsx'] },
    connect: true,
    start: HOME_READY,
    steps: [
      step(
        'a-opening',
        [click(label('Open'))],
        see(
          'Opening contabo',
          'Reached contabo through your Troupe account',
          'This device is allowed',
          'Loading projects and chats',
          'Back to your computers'
        )
      )
    ]
  }
]
