import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { mockProject } from '@/lib/test-utils/store'
import { ProjectIcon, projectMonogram } from './ProjectIcon'

describe('ProjectIcon', () => {
  it('renders the icon image on the avatar tile when project.icon is set', () => {
    const project = mockProject({
      color: 'green',
      icon: { dataUri: 'data:image/svg+xml;base64,QUJD', mime: 'image/svg+xml', source: 'file' }
    })
    const { container } = render(<ProjectIcon project={project} size={16} />)
    const tile = container.firstElementChild as HTMLElement
    expect(tile.className).toContain('project-avatar')
    expect(tile.hasAttribute('data-has-image')).toBe(true)
    expect(tile.getAttribute('data-project-color')).toBe('green')
    // The backing + ring group the tile clips once.
    expect(tile.querySelector('.project-avatar-media')).not.toBeNull()
    const img = container.querySelector('img')
    expect(img?.getAttribute('src')).toBe('data:image/svg+xml;base64,QUJD')
    expect(img?.className).toContain('project-avatar-image')
    expect(img?.getAttribute('draggable')).toBe('false')
    expect(img?.getAttribute('alt')).toBe('')
  })

  it('renders the sheen-and-ring monogram tile when no icon is resolved', () => {
    const project = mockProject({ name: 'termul', color: 'purple' })
    const { container } = render(<ProjectIcon project={project} size={16} />)
    expect(container.querySelector('img')).toBeNull()
    const tile = container.firstElementChild as HTMLElement
    expect(tile.textContent).toBe('T')
    // `.project-avatar` paints the sheen gradient and the 0.5px inset ring;
    // the color picks the fill/ring token pair.
    expect(tile.className).toContain('project-avatar')
    expect(tile.getAttribute('data-project-color')).toBe('purple')
    expect(tile.hasAttribute('data-has-image')).toBe(false)
    // Decorative glyph inside rows that already carry the name.
    expect(tile.getAttribute('aria-hidden')).toBe('true')
  })

  it('keeps a fixed square and sizes the letter to the tile (11 px on 16 px)', () => {
    const project = mockProject({ name: 'alpha' })
    const { container } = render(<ProjectIcon project={project} size={16} />)
    const tile = container.firstElementChild as HTMLElement
    expect(tile.style.width).toBe('16px')
    expect(tile.style.height).toBe('16px')
    expect(tile.style.fontSize).toBe('11px')
    const big = render(<ProjectIcon project={project} size={40} />).container
      .firstElementChild as HTMLElement
    expect(big.style.width).toBe('40px')
    expect(big.style.fontSize).toBe('28px')
  })

  it('falls back to a placeholder letter for an empty name', () => {
    const project = mockProject({ name: '', color: 'gray' })
    const { container } = render(<ProjectIcon project={project} />)
    expect(container.firstElementChild?.textContent).toBe('?')
  })

  it('uses only semantic tokens — no Tailwind palette primitives', () => {
    const project = mockProject({ color: 'red' })
    const { container } = render(<ProjectIcon project={project} />)
    const cls = container.firstElementChild?.className ?? ''
    for (const banned of ['text-white', 'bg-black', 'bg-red-500', 'text-gray-']) {
      expect(cls).not.toContain(banned)
    }
  })
})

describe('.project-avatar image backing (index.css)', () => {
  const css = readFileSync(join(dirname(fileURLToPath(import.meta.url)), '..', 'index.css'), 'utf8')

  it('puts an icon on the neutral muted surface, never the project colour, under the ring', () => {
    // Every block a pseudo-element's own rule (or a shared one) declares.
    const rules = (pseudo: string): string =>
      [...css.matchAll(new RegExp(`\\.project-avatar-media::${pseudo}\\s*\\{([^}]*)\\}`, 'g'))]
        .map((m) => m[1])
        .join('\n')
    const backing = rules('before')
    expect(backing).toContain('background: oklch(var(--muted))')
    expect(backing).not.toContain('--avatar-fill')
    // The 0.5px ring stays drawn over the image.
    const ring = rules('after')
    expect(ring).toContain('inset 0 0 0 0.5px oklch(var(--avatar-ring))')
  })
})

describe('projectMonogram', () => {
  it('takes the first grapheme, upper-cased', () => {
    expect(projectMonogram('troupe')).toBe('T')
    expect(projectMonogram('  spaced')).toBe('S')
    expect(projectMonogram('élan')).toBe('É')
    expect(projectMonogram('')).toBe('?')
  })
})
