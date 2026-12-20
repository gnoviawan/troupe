import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { svgWithIntrinsicSize } from './project-icon-image'

/** QA's `star.svg`: a `viewBox` alone, a full-bleed rect. */
const STAR = readFileSync(
  join(__dirname, '../../../tools/parity/fixtures/project-icons/star-viewbox-only.svg'),
  'utf8'
)

function rootSize(markup: string): [string | null, string | null] {
  const root = new DOMParser().parseFromString(markup, 'image/svg+xml').documentElement
  return [root.getAttribute('width'), root.getAttribute('height')]
}

describe('svgWithIntrinsicSize', () => {
  it('gives a viewBox-only SVG the icon size, so it fills the whole tile', () => {
    const sized = svgWithIntrinsicSize(STAR)
    expect(sized).not.toBeNull()
    expect(rootSize(sized!)).toEqual(['128', '128'])
    // The drawing itself is untouched.
    expect(sized).toContain('viewBox="0 0 24 24"')
    expect(sized).toContain('<path')
  })

  it('keeps the viewBox aspect with the short side at 128, for the centre crop', () => {
    const wide = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0,0,48,24"/>'
    expect(rootSize(svgWithIntrinsicSize(wide)!)).toEqual(['256', '128'])
    const tall = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 40" width="100%"/>'
    expect(rootSize(svgWithIntrinsicSize(tall)!)).toEqual(['128', '512'])
    // Neither a size nor a box: square.
    expect(rootSize(svgWithIntrinsicSize('<svg xmlns="http://www.w3.org/2000/svg"/>')!)).toEqual([
      '128',
      '128'
    ])
  })

  it('leaves an SVG that has a px size, and markup that is not an SVG', () => {
    expect(
      svgWithIntrinsicSize('<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32px"/>')
    ).toBeNull()
    expect(svgWithIntrinsicSize('<html/>')).toBeNull()
    expect(svgWithIntrinsicSize('not markup')).toBeNull()
  })
})
