import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { ServerQrPanel } from './ServerQrPanel'

// The tunnel address form lives in Settings > Remote access > How devices
// connect (ConnectionGroup.test.tsx); this file keeps the pairing QR panel.
vi.mock('qrcode.react', () => ({
  QRCodeSVG: ({ value }: { value: string }) => <div data-testid="qr" data-value={value} />
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))

afterEach(cleanup)

describe('Server pairing QR', () => {
  it('uses the pairing URL from pairing.create for QR and share copy without printing the secret', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    const createPairing = vi.fn().mockResolvedValue({
      url: 'https://troupe.example.com/#pair=private&host=h1&key=k1',
      expiresAt: Date.now() + 120_000
    })
    render(
      <ServerQrPanel
        allowWrites={false}
        remotePolicy="unrestricted"
        createPairing={createPairing}
      />
    )
    await waitFor(() =>
      expect(screen.getByTestId('qr').getAttribute('data-value')).toBe(
        'https://troupe.example.com/#pair=private&host=h1&key=k1'
      )
    )
    expect(screen.getByText('https://troupe.example.com/')).toBeTruthy()
    expect(document.body.textContent).not.toContain('private')
    fireEvent.click(screen.getByRole('button', { name: 'Copy server link' }))
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        'https://troupe.example.com/#pair=private&host=h1&key=k1'
      )
    )
  })
})
