import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { FrontmatterProperties } from './FrontmatterProperties'

/** Opens the panel, which starts folded. */
function unfold(): void {
  fireEvent.click(screen.getByRole('button', { name: /^properties/i }))
}

describe('FrontmatterProperties', () => {
  it('starts folded and says what the file is on its header', () => {
    render(
      <FrontmatterProperties
        data={{ title: 'Doc', created: '2026-12-22', status: 'draft', type: '', tags: ['a'] }}
        onChange={vi.fn()}
      />
    )

    const header = screen.getByRole('button', { name: /^properties/i })
    expect(header).toHaveAttribute('aria-expanded', 'false')
    expect(screen.getByText('5')).toBeTruthy()
    expect(screen.getByText('draft · 2026-12-22')).toBeTruthy()
    expect(screen.queryByLabelText('title')).toBeNull()

    fireEvent.click(header)
    expect(header).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByLabelText('title')).toHaveValue('Doc')
    expect(screen.queryByText('draft · 2026-12-22')).toBeNull()
  })

  it('rejects empty key without calling onChange', () => {
    const onChange = vi.fn()
    render(<FrontmatterProperties data={{ title: 'Doc' }} onChange={onChange} />)
    unfold()

    fireEvent.click(screen.getByRole('button', { name: /add property/i }))
    fireEvent.click(screen.getByRole('button', { name: /^add$/i }))

    expect(screen.getByText('Key cannot be empty')).toBeTruthy()
    expect(onChange).not.toHaveBeenCalled()
  })

  it('rejects duplicate key without calling onChange', () => {
    const onChange = vi.fn()
    render(<FrontmatterProperties data={{ title: 'Doc' }} onChange={onChange} />)
    unfold()

    fireEvent.click(screen.getByRole('button', { name: /add property/i }))
    fireEvent.change(screen.getByPlaceholderText('Property key'), {
      target: { value: 'title' }
    })
    fireEvent.click(screen.getByRole('button', { name: /^add$/i }))

    expect(screen.getByText('Key already exists')).toBeTruthy()
    expect(onChange).not.toHaveBeenCalled()
  })

  it('commits an edited scalar on blur without losing its accessible label', () => {
    const onChange = vi.fn()
    render(<FrontmatterProperties data={{ title: 'Doc' }} onChange={onChange} />)
    unfold()

    const titleInput = screen.getByLabelText('title')
    fireEvent.focus(titleInput)
    fireEvent.change(titleInput, { target: { value: 'Readable Doc' } })
    fireEvent.blur(titleInput)

    expect(onChange).toHaveBeenCalledWith({ title: 'Readable Doc' })
    expect(screen.getByLabelText('title')).toBe(titleInput)
  })

  it('removeKey calls onChange with the key removed', () => {
    const onChange = vi.fn()
    render(<FrontmatterProperties data={{ title: 'Doc', status: 'draft' }} onChange={onChange} />)
    unfold()

    fireEvent.click(screen.getByRole('button', { name: 'Remove status' }))

    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange).toHaveBeenCalledWith({ title: 'Doc' })
  })

  it('removeArrayItem calls onChange with updated array', () => {
    const onChange = vi.fn()
    render(<FrontmatterProperties data={{ context: ['alpha', 'beta'] }} onChange={onChange} />)
    unfold()

    expect(screen.getByRole('group', { name: 'context' })).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Remove alpha from context' }))

    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange).toHaveBeenCalledWith({ context: ['beta'] })
  })

  it('labels nested read-only values by their property key', () => {
    render(
      <FrontmatterProperties
        data={{ metadata: { kind: 'nested', display: 'path: /very/long/value' } }}
        onChange={vi.fn()}
      />
    )
    unfold()

    expect(screen.getByRole('group', { name: 'metadata' })).toBeTruthy()
  })
})
