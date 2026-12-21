// The ACP store's steer scenarios for `acp.ts`: a `user_steer` the host
// recorded mid-turn (`_onUserSteer` in `slices/transcript.ts`). The queue's
// Steer itself waits on the `steer_prompt` reply, which the recorder does not
// reach; `prompting.test.ts` and `steer_tests.rs` cover it.
import type { Scenario } from '../record'
import { AGENT, chunk, ev, message, S, seeded, text } from './acp-fixtures'

const steer = (seq: number, steerId: string | undefined = 'q-1') =>
  ev(
    '_onUserSteer',
    {
      agentId: AGENT,
      sessionId: S,
      turnId: 'seed-turn',
      ...(steerId === undefined ? {} : { steerId }),
      content: [text('use staging')]
    },
    seq
  )

export const steerScenarios: Scenario[] = [
  {
    name: 'a_steer_splits_the_reply_and_keeps_the_turn',
    initial: seeded(),
    steps: [chunk('1 2 3', {}, 2), steer(3), chunk('PINEAPPLE', {}, 4)]
  },
  {
    name: 'a_repeated_steer_adds_one_bubble',
    initial: seeded(),
    steps: [steer(3), steer(3)]
  },
  {
    name: 'a_steer_without_an_id_gets_a_new_one',
    initial: seeded(),
    steps: [steer(3, undefined)]
  },
  {
    name: 'a_steer_drops_its_queued_copy',
    initial: seeded(
      {},
      {
        promptQueues: {
          [S]: [
            { id: 'q-1', blocks: [text('use staging')], createdAt: 1 },
            { id: 'q-2', blocks: [text('then the docs')], createdAt: 2 }
          ]
        }
      }
    ),
    steps: [steer(3)]
  },
  {
    // Another device sends the turn's prompt text again after a steer: a new
    // turn id is a new prompt, not an echo of the older bubble.
    name: 'a_remote_prompt_repeating_an_older_one_after_a_steer_is_kept',
    initial: seeded(
      { activeTurn: false, openTurnId: null },
      {
        messages: {
          [S]: [
            message('turn:t1', 'user', 'matrix hold'),
            message('steer:q-1', 'user', 'use staging', { steered: true })
          ]
        }
      }
    ),
    steps: [ev('_onUserPrompt', { sessionId: S, turnId: 't2', content: [text('matrix hold')] }, 5)]
  },
  {
    name: 'an_echo_of_the_same_turn_after_a_steer_adds_nothing',
    initial: seeded(
      { activeTurn: false, openTurnId: null },
      {
        messages: {
          [S]: [
            message('turn:t1', 'user', 'matrix hold'),
            message('steer:q-1', 'user', 'use staging', { steered: true })
          ]
        }
      }
    ),
    steps: [ev('_onUserPrompt', { sessionId: S, turnId: 't1', content: [text('matrix hold')] }, 5)]
  },
  {
    name: 'a_steer_for_an_unknown_session_is_dropped',
    initial: seeded({}, { sessions: {} }),
    steps: [steer(3)]
  }
]
