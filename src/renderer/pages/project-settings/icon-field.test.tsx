import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { CUSTOM_ICON_ERRORS, customIconFileError } from '@/lib/project-icon-image'
import { ProjectIconField } from './icon-field'

const { mockSetCustomIcon, mockDataUri } = vi.hoisted(() => ({
  mockSetCustomIcon: vi.fn(),
  mockDataUri: vi.fn()
}))

vi.mock('@/lib/project-custom-icons', () => ({ setProjectCustomIcon: mockSetCustomIcon }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('@/lib/project-icon-image', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/project-icon-image')>()
  return { ...actual, customIconDataUri: mockDataUri }
})

const CUSTOM = {
  dataUri: 'data:image/png;base64,QQ==',
  mime: 'image/png',
  source: 'custom' as const
}

function pick(file: File): void {
  fireEvent.change(screen.getByTestId('project-icon-input'), { target: { files: [file] } })
}

describe('customIconFileError', () => {
  it('refuses a file over 1 MB', () => {
    expect(customIconFileError({ name: 'big.png', type: 'image/png', size: 1024 * 1024 + 1 })).toBe(
      CUSTOM_ICON_ERRORS.tooLarge
    )
    expect(customIconFileError({ name: 'ok.png', type: 'image/png', size: 1024 * 1024 })).toBeNull()
  })

  it('accepts png, jpg, webp, svg and ico by type or extension, and nothing else', () => {
    for (const name of ['a.png', 'a.jpg', 'a.jpeg', 'a.webp', 'a.svg', 'a.ico']) {
      expect(customIconFileError({ name, type: '', size: 10 }), name).toBeNull()
    }
    expect(customIconFileError({ name: 'x', type: 'image/svg+xml', size: 10 })).toBeNull()
    expect(customIconFileError({ name: 'a.gif', type: 'image/gif', size: 10 })).toBe(
      CUSTOM_ICON_ERRORS.unsupported
    )
  })
})

describe('ProjectIconField', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockSetCustomIcon.mockResolvedValue(null)
  })

  it('previews the draft monogram at 40 px and offers Upload image… without a custom icon', () => {
    render(
      <ProjectIconField projectId="p1" name="atlas" color="blue" icon={undefined} errorId="e" />
    )
    const tile = document.querySelector('.project-avatar') as HTMLElement
    expect(tile.style.width).toBe('40px')
    expect(tile.textContent).toBe('A')
    expect(tile.getAttribute('data-project-color')).toBe('blue')
    expect(screen.getByRole('button', { name: 'Upload image…' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Reset to default' })).toBeNull()
  })

  it('shows Change… and Reset to default once a custom icon is set', () => {
    render(<ProjectIconField projectId="p1" name="atlas" color="blue" icon={CUSTOM} errorId="e" />)
    expect(screen.getByRole('button', { name: 'Change…' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Reset to default' })).toBeTruthy()
  })

  it('shows an inline error and saves nothing when the image is too large', async () => {
    mockDataUri.mockRejectedValue(new Error(CUSTOM_ICON_ERRORS.tooLarge))
    render(
      <ProjectIconField projectId="p1" name="atlas" color="blue" icon={undefined} errorId="e" />
    )
    pick(new File(['x'], 'big.png', { type: 'image/png' }))
    const alert = await screen.findByRole('alert')
    expect(alert.textContent).toBe(CUSTOM_ICON_ERRORS.tooLarge)
    expect(alert.id).toBe('e')
    expect(mockSetCustomIcon).not.toHaveBeenCalled()
  })

  it('stores the downscaled PNG as the custom icon', async () => {
    mockDataUri.mockResolvedValue('data:image/png;base64,UE5H')
    render(
      <ProjectIconField projectId="p1" name="atlas" color="blue" icon={undefined} errorId="e" />
    )
    pick(new File(['x'], 'logo.svg', { type: 'image/svg+xml' }))
    await waitFor(() =>
      expect(mockSetCustomIcon).toHaveBeenCalledWith('p1', {
        dataUri: 'data:image/png;base64,UE5H',
        mime: 'image/png',
        source: 'custom'
      })
    )
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('Reset to default removes the custom icon', async () => {
    render(<ProjectIconField projectId="p1" name="atlas" color="blue" icon={CUSTOM} errorId="e" />)
    fireEvent.click(screen.getByRole('button', { name: 'Reset to default' }))
    await waitFor(() => expect(mockSetCustomIcon).toHaveBeenCalledWith('p1', null))
  })

  it('shows the save failure inline', async () => {
    mockDataUri.mockResolvedValue('data:image/png;base64,UE5H')
    mockSetCustomIcon.mockResolvedValue('Could not save the icon. Try again.')
    render(
      <ProjectIconField projectId="p1" name="atlas" color="blue" icon={undefined} errorId="e" />
    )
    pick(new File(['x'], 'logo.png', { type: 'image/png' }))
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Could not save the icon. Try again.'
    )
  })
})
