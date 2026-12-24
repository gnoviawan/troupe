import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { SecretCard } from './SecretCard'

const { answerSecret } = vi.hoisted(() => ({ answerSecret: vi.fn() }))
vi.mock('@/lib/acp-transport', () => ({
  getAcpTransport: () => ({ answerSecret })
}))
const question = {
  questionId: 'secret:FOO:id',
  sessionId: 'chat',
  agentId: 'agent',
  question: 'API access',
  options: []
}
beforeEach(() => {
  answerSecret.mockReset().mockResolvedValue(undefined)
})
describe('SecretCard', () => {
  it('sends only through the secret transport and clears the field', async () => {
    render(<SecretCard question={question} />)
    const input = screen.getByLabelText('FOO')
    expect(input).toHaveAttribute('type', 'password')
    expect(input).toHaveAttribute('autocomplete', 'off')
    fireEvent.change(input, { target: { value: 'private-value' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() =>
      expect(answerSecret).toHaveBeenCalledWith('secret:FOO:id', 'chat', 'private-value')
    )
    expect(input).toHaveValue('')
    expect(screen.queryByText('private-value')).not.toBeInTheDocument()
  })
  it('validates length and cancels without the typed value', async () => {
    render(<SecretCard question={question} />)
    fireEvent.change(screen.getByLabelText('FOO'), {
      target: { value: 'abc' }
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(answerSecret).not.toHaveBeenCalled()
    expect(screen.getByRole('alert')).toHaveTextContent('at least 4')
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(answerSecret).toHaveBeenCalledWith('secret:FOO:id', 'chat', null))
  })
  it('shows a generic failure and lets the user retry', async () => {
    answerSecret.mockRejectedValue(new Error('sensitive backend detail'))
    render(<SecretCard question={question} />)
    fireEvent.change(screen.getByLabelText('FOO'), {
      target: { value: 'private-value' }
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent('Could not save credential. Try again.')
    )
    expect(screen.queryByText('sensitive backend detail')).not.toBeInTheDocument()
  })
  it('focuses the field when the focus request turns true, and not before', () => {
    const { rerender } = render(<SecretCard question={question} />)
    expect(screen.getByLabelText('FOO')).not.toHaveFocus()
    rerender(<SecretCard question={question} autoFocus />)
    expect(screen.getByLabelText('FOO')).toHaveFocus()
  })
})
