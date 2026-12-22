import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { availableColors } from '@/lib/colors'
import { mockProject } from '@/lib/test-utils/store'
import type { ProjectColor } from '@/types/project'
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
    // An image tile never takes the project color.
    expect(tile.hasAttribute('data-tinted')).toBe(false)
    const img = container.querySelector('img')
    expect(img?.getAttribute('src')).toBe('data:image/svg+xml;base64,QUJD')
    expect(img?.className).toContain('project-avatar-image')
    expect(img?.getAttribute('draggable')).toBe('false')
    expect(img?.getAttribute('alt')).toBe('')
  })

  it('tints the monogram tile with a picked color when no icon is resolved', () => {
    const project = mockProject({ name: 'termul', color: 'purple' })
    const { container } = render(<ProjectIcon project={project} size={16} />)
    expect(container.querySelector('img')).toBeNull()
    const tile = container.firstElementChild as HTMLElement
    expect(tile.textContent).toBe('T')
    // `.project-avatar` paints the glaze and the rim; the color picks the fill.
    expect(tile.className).toContain('project-avatar')
    expect(tile.getAttribute('data-project-color')).toBe('purple')
    expect(tile.hasAttribute('data-tinted')).toBe(true)
    expect(tile.hasAttribute('data-has-image')).toBe(false)
    // Decorative glyph inside rows that already carry the name.
    expect(tile.getAttribute('aria-hidden')).toBe('true')
  })

  // `amber` stands for a name outside ProjectColor: the GitHub clone picks some.
  it.each(['blue', 'gray', 'amber'])('leaves the monogram tile neutral for %s', (color) => {
    const project = mockProject({ name: 'termul', color: color as ProjectColor })
    const { container } = render(<ProjectIcon project={project} size={16} />)
    const tile = container.firstElementChild as HTMLElement
    expect(tile.textContent).toBe('T')
    expect(tile.hasAttribute('data-tinted')).toBe(false)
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

describe('.project-avatar (index.css)', () => {
  const css = readFileSync(join(dirname(fileURLToPath(import.meta.url)), '..', 'index.css'), 'utf8')

  it('takes the project color only on a tinted tile, and has a fill for each picked color', () => {
    const colored = [...css.matchAll(/^\s*(\.project-avatar\S*\[data-project-color="(\w+)"\])/gm)]
    expect(colored.map((m) => m[2]).sort()).toEqual(
      availableColors.filter((color) => color !== 'blue' && color !== 'gray').sort()
    )
    for (const [, selector] of colored) expect(selector).toContain('[data-tinted]')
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
