import { describe, expect, it } from 'vitest'
import { groupProjectsPhrase } from './rail-dialogs'

describe('groupProjectsPhrase', () => {
  it('names the projects a group delete takes, so a swap for another one shows', () => {
    expect(groupProjectsPhrase([])).toBe('no projects')
    expect(groupProjectsPhrase(['Alpha'])).toBe('its project Alpha')
    expect(groupProjectsPhrase(['Alpha', 'Beta'])).toBe('its 2 projects (Alpha, Beta)')
  })
})
