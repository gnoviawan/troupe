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

/** `width`/`height` as a plain px length, or null (absent, a percentage, another unit). */
function pxLength(value: string | null): number | null {
  const match = value?.trim().match(/^(\d*\.?\d+(?:e[+-]?\d+)?)(px)?$/i)
  const px = match ? Number(match[1]) : Number.NaN
  return Number.isFinite(px) && px > 0 ? px : null
}

/** The `viewBox` width over its height, or null when it is not a usable box. */
function viewBoxAspect(value: string | null): number | null {
  const parts = (value ?? '')
    .trim()
    .split(/[\s,]+/)
    .map(Number)
  if (parts.length !== 4 || !parts.every(Number.isFinite)) return null
  const [, , width, height] = parts as [number, number, number, number]
  return width > 0 && height > 0 ? width / height : null
}

/**
 * An SVG with no px `width` and `height` (a `viewBox` alone) has no intrinsic
 * size, and Chromium rasterizes it at a default size that `drawImage`'s source
 * rectangle does not match: the icon landed in 85% of the tile, shifted up
 * and left. The markup with an explicit size instead (the `viewBox` aspect,
 * the short side {@link CUSTOM_ICON_PX}), or null when it has one already or
 * is not an SVG document. The Rune client sizes it the same way
 * (`svg_with_size` in `project_icon_upload.rs`).
 */
export function svgWithIntrinsicSize(markup: string): string | null {
  const document = new DOMParser().parseFromString(markup, 'image/svg+xml')
  const root = document.documentElement
  if (root.localName !== 'svg' || document.getElementsByTagName('parsererror').length > 0) {
    return null
  }
  if (pxLength(root.getAttribute('width')) && pxLength(root.getAttribute('height'))) return null
  const aspect = viewBoxAspect(root.getAttribute('viewBox')) ?? 1
  const [width, height] =
    aspect >= 1
      ? [CUSTOM_ICON_PX * aspect, CUSTOM_ICON_PX]
      : [CUSTOM_ICON_PX, CUSTOM_ICON_PX / aspect]
  root.setAttribute('width', String(width))
  root.setAttribute('height', String(height))
  return new XMLSerializer().serializeToString(document)
}

const isSvg = (file: Pick<File, 'name' | 'type'>): boolean =>
  file.type === 'image/svg+xml' || /\.svg$/i.test(file.name)

/** What the browser decodes: an SVG with an explicit size ({@link svgWithIntrinsicSize}). */
async function decodable(file: File): Promise<Blob> {
  if (!isSvg(file)) return file
  const sized = svgWithIntrinsicSize(await file.text())
  return sized === null ? file : new Blob([sized], { type: 'image/svg+xml' })
}

async function decode(file: File): Promise<HTMLImageElement> {
  const url = URL.createObjectURL(await decodable(file))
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
  // An SVG is given its size before decoding; one that still decodes at 0×0 fills the square.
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
