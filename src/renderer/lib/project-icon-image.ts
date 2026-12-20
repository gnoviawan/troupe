/**
 * Turns an image file the user picked in Project settings → Icon into the
 * custom icon payload: a 128 px square PNG `data:` URI, centre-cropped like
 * `object-fit: cover`. Every format (SVG included) is rasterized through a
 * canvas, so no SVG markup or script ever reaches the stored icon.
 *
 * The Rune client applies the same limits and copy
 * (`apps/rune/crates/app/src/project_icon_upload.rs`).
 */

/** Edge of the stored icon, in px. */
export const CUSTOM_ICON_PX = 128
/** Largest file accepted before it is decoded. */
export const CUSTOM_ICON_MAX_BYTES = 1024 * 1024
/** `<input accept>` for the picker. */
export const CUSTOM_ICON_ACCEPT =
  '.png,.jpg,.jpeg,.webp,.svg,.ico,image/png,image/jpeg,image/webp,image/svg+xml,image/x-icon,image/vnd.microsoft.icon'

export const CUSTOM_ICON_ERRORS = {
  unsupported: 'Unsupported image. Use a PNG, JPG, WebP, SVG or ICO file.',
  tooLarge: 'Image is too large. Pick a file under 1 MB.',
  unreadable: 'Could not read this image.'
} as const

const TYPES = new Set([
  'image/png',
  'image/jpeg',
  'image/webp',
  'image/svg+xml',
  'image/x-icon',
  'image/vnd.microsoft.icon'
])
const EXTENSIONS = /\.(png|jpe?g|webp|svg|ico)$/i

/** The inline error for a picked file, or null when it may be decoded. */
export function customIconFileError(file: Pick<File, 'name' | 'type' | 'size'>): string | null {
  if (!TYPES.has(file.type) && !EXTENSIONS.test(file.name)) return CUSTOM_ICON_ERRORS.unsupported
  if (file.size > CUSTOM_ICON_MAX_BYTES) return CUSTOM_ICON_ERRORS.tooLarge
  return null
}

async function decode(file: File): Promise<HTMLImageElement> {
  const url = URL.createObjectURL(file)
  try {
    const image = new Image()
    image.decoding = 'async'
    image.src = url
    await image.decode()
    return image
  } finally {
    // The decoded image keeps its pixels; the object URL is not needed past decode.
    URL.revokeObjectURL(url)
  }
}

/** The picked file as a 128 px PNG `data:` URI; throws with a user-facing message. */
export async function customIconDataUri(file: File): Promise<string> {
  const fileError = customIconFileError(file)
  if (fileError) throw new Error(fileError)
  let image: HTMLImageElement
  try {
    image = await decode(file)
  } catch {
    throw new Error(CUSTOM_ICON_ERRORS.unreadable)
  }
  // An SVG without intrinsic size decodes at 0×0: draw it to the full square.
  const width = image.naturalWidth || CUSTOM_ICON_PX
  const height = image.naturalHeight || CUSTOM_ICON_PX
  const side = Math.min(width, height)
  const canvas = document.createElement('canvas')
  canvas.width = CUSTOM_ICON_PX
  canvas.height = CUSTOM_ICON_PX
  const context = canvas.getContext('2d')
  if (!context) throw new Error(CUSTOM_ICON_ERRORS.unreadable)
  context.imageSmoothingEnabled = true
  context.imageSmoothingQuality = 'high'
  context.drawImage(
    image,
    (width - side) / 2,
    (height - side) / 2,
    side,
    side,
    0,
    0,
    CUSTOM_ICON_PX,
    CUSTOM_ICON_PX
  )
  const dataUri = canvas.toDataURL('image/png')
  if (!dataUri.startsWith('data:image/png')) throw new Error(CUSTOM_ICON_ERRORS.unreadable)
  return dataUri
}
