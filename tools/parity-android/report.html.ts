/**
 * Renders the parity report: `index.html` with one row per screen and the
 * known nits, and the markdown job summary. A PWA screen shows the PWA,
 * Android, diff, score and bounds table. A mockup screen shows the PWA as the
 * before picture, the mockup, Android, the diff against the mockup and the
 * score. The summary lists every mockup screen and the worst five PWA screens.
 */

import { type BoundsRow, type ScreenResult, TOLERANCE_DP } from './compare'
import { KNOWN_NITS } from './screens'

const esc = (text: string) =>
  text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

const fmt = (n: number) => (Number.isInteger(n) ? String(n) : n.toFixed(1))

export function scoreText(result: ScreenResult): string {
  if (result.mockup !== null) {
    if (!result.android) return 'missing Android capture'
    return result.pixel ? `${result.pixel.score.toFixed(1)}%` : 'missing mockup image'
  }
  if (!result.pwa || !result.android) {
    const missing = [!result.pwa && 'PWA', !result.android && 'Android']
      .filter(Boolean)
      .join(' and ')
    return `missing ${missing} capture`
  }
  return `${result.pixel ? result.pixel.score.toFixed(1) : '?'}%`
}

const referenceText = (r: ScreenResult) =>
  r.mockup === null ? 'PWA (gated)' : `mockup <code>${esc(r.mockup)}</code> (reported)`

/** Worst first: a missing capture, then the most bounds failures, then the lowest pixel score. */
export function rankScreens(results: ScreenResult[]): ScreenResult[] {
  const complete = (r: ScreenResult) => Number(r.android && (r.mockup !== null || r.pwa))
  return [...results].sort(
    (a, b) =>
      complete(a) - complete(b) ||
      b.boundsFailures - a.boundsFailures ||
      (a.pixel?.score ?? 0) - (b.pixel?.score ?? 0)
  )
}

function boxText(row: BoundsRow, side: 'pwa' | 'android'): string {
  const box = row[side]
  return box
    ? `${fmt(box.x)}, ${fmt(box.y)} &middot; ${fmt(box.width)}&times;${fmt(box.height)}`
    : '&mdash;'
}

function boundsTable(rows: BoundsRow[]): string {
  if (rows.length === 0) return '<p class="muted">No tagged elements on either side.</p>'
  const body = rows
    .map(
      (row) => `<tr class="${row.status}">
  <td><code>${esc(row.tag)}</code>${row.index ? ` #${row.index}` : ''}</td>
  <td>${boxText(row, 'pwa')}</td>
  <td>${boxText(row, 'android')}</td>
  <td>${row.delta === null ? '&mdash;' : `${fmt(row.delta)} dp`}</td>
  <td>${row.status}</td>
</tr>`
    )
    .join('\n')
  return `<table class="bounds"><thead><tr><th>Tag</th><th>PWA x, y &middot; w&times;h (dp)</th><th>Android</th><th>Largest edge delta</th><th>Status</th></tr></thead><tbody>
${body}
</tbody></table>`
}

function nitsFor(screen: string): string {
  const nits = KNOWN_NITS.filter((nit) => nit.screen === screen)
  if (nits.length === 0) return ''
  return `<ul class="nits">${nits
    .map(
      (nit) =>
        `<li data-nit="${nit.id}"><strong>Known nit, ${esc(nit.id)}</strong> (<code>${esc(nit.tag)}</code>): ${esc(nit.note)}</li>`
    )
    .join('')}</ul>`
}

function image(src: string | null, alt: string): string {
  return src
    ? `<a href="${src}"><img src="${src}" alt="${esc(alt)}" loading="lazy"></a>`
    : '<div class="none">no capture</div>'
}

function pwaSection(r: ScreenResult): string {
  return `<h2>${esc(r.name)} <span class="score" data-score="${r.pixel?.score ?? ''}">${scoreText(r)}</span> <span class="fails">${r.boundsFailures} bounds failure${r.boundsFailures === 1 ? '' : 's'}</span></h2>
  <p class="muted">${esc(r.title)}. Theme ${r.theme}. Reference: the PWA capture.${r.pixel?.sizeNote ? ` ${esc(r.pixel.sizeNote)}.` : ''}</p>
  ${nitsFor(r.name)}
  <div class="shots">
    <figure><figcaption>PWA</figcaption>${image(r.pwa ? `${r.name}.pwa.png` : null, `${r.name} PWA`)}</figure>
    <figure><figcaption>Android</figcaption>${image(r.android ? `${r.name}.android.png` : null, `${r.name} Android`)}</figure>
    <figure><figcaption>Diff (red differs)</figcaption>${image(r.pixel ? `${r.name}.diff.png` : null, `${r.name} diff`)}</figure>
  </div>
  ${boundsTable(r.bounds)}`
}

function mockupSection(r: ScreenResult, id: string): string {
  const mockup = r.android && !r.pixel ? null : `${r.name}.mockup.png`
  return `<h2>${esc(r.name)} <span class="score" data-score="${r.pixel?.score ?? ''}">${scoreText(r)}</span> <span class="fails">against mockup <code>${esc(id)}</code>, reported only</span></h2>
  <p class="muted">${esc(r.title)}. Theme ${r.theme}. Reference: the redesign mockup <code>${esc(id)}</code> at 412&times;915. Reported only, with no bounds check, so it never fails the job.${r.pixel?.sizeNote ? ` ${esc(r.pixel.sizeNote)}.` : ''}</p>
  ${nitsFor(r.name)}
  <div class="shots">
    <figure><figcaption>PWA (before)</figcaption>${image(r.pwa ? `${r.name}.pwa.png` : null, `${r.name} PWA`)}</figure>
    <figure><figcaption>Mockup</figcaption>${image(mockup, `${r.name} mockup`)}</figure>
    <figure><figcaption>Android</figcaption>${image(r.android ? `${r.name}.android.png` : null, `${r.name} Android`)}</figure>
    <figure><figcaption>Diff against the mockup (red differs)</figcaption>${image(r.pixel ? `${r.name}.diff.png` : null, `${r.name} diff`)}</figure>
  </div>`
}

export function renderReport(results: ScreenResult[], meta = ''): string {
  const ranked = rankScreens(results)
  const rows = results
    .map(
      (r) => `<section class="screen" id="${r.name}">
  ${r.mockup === null ? pwaSection(r) : mockupSection(r, r.mockup)}
</section>`
    )
    .join('\n')
  const index = ranked
    .map(
      (r) =>
        `<tr><td><a href="#${r.name}">${esc(r.name)}</a></td><td>${referenceText(r)}</td><td>${scoreText(r)}</td><td>${r.mockup === null ? r.boundsFailures : '&mdash;'}</td></tr>`
    )
    .join('\n')
  const nits = KNOWN_NITS.map(
    (nit) =>
      `<li data-nit="${nit.id}"><strong>${esc(nit.id)}</strong> on <a href="#${nit.screen}">${nit.screen}</a> (<code>${esc(nit.tag)}</code>): ${esc(nit.note)}</li>`
  ).join('\n')
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Android parity report</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
  body { font: 14px/1.5 system-ui, sans-serif; margin: 24px; background: #0f1011; color: #e5e5e6; }
  a { color: #3b9eff; }
  .muted { color: #8a8f98; }
  table { border-collapse: collapse; margin: 8px 0 16px; }
  th, td { border-bottom: 1px solid #242526; padding: 4px 10px; text-align: left; font-variant-numeric: tabular-nums; }
  tr.fail td { color: #ef4444; }
  tr.missing-android td, tr.missing-pwa td { color: #eab305; }
  .shots { display: flex; gap: 12px; flex-wrap: wrap; }
  figure { margin: 0; }
  figcaption { color: #8a8f98; margin-bottom: 4px; }
  img { width: 260px; border: 1px solid #242526; display: block; }
  .none { width: 260px; height: 578px; border: 1px dashed #242526; display: grid; place-items: center; color: #8a8f98; }
  .screen { border-top: 1px solid #242526; padding-top: 12px; margin-top: 24px; }
  .score { font-weight: 600; margin-left: 8px; }
  .fails { color: #8a8f98; font-weight: normal; font-size: 13px; margin-left: 8px; }
</style></head><body>
<h1>Android parity report</h1>
<p class="muted">Android (Roborazzi, 412&times;915 dp at xxhdpi) against each screen's reference, one fixture (<code>tools/parity-android/fixture.json</code>). A screen the approved redesign covers is scored against its mockup image at 412&times;915 and never fails the job. Any other screen is scored against the PWA (React client, 412&times;915), and its bounds must match within ${TOLERANCE_DP} dp on every edge. Score: share of pixels that match perceptually.${meta ? ` ${esc(meta)}` : ''}</p>
<h2>Screens, worst first</h2>
<table><thead><tr><th>Screen</th><th>Reference</th><th>Score</th><th>Bounds failures</th></tr></thead><tbody>
${index}
</tbody></table>
<h2>Known parity nits</h2>
${nits ? `<ul>\n${nits}\n</ul>` : '<p class="muted">None.</p>'}
${rows}
</body></html>
`
}

export function renderSummary(results: ScreenResult[]): string {
  const gated = results.filter((r) => r.mockup === null)
  const mockups = rankScreens(results.filter((r) => r.mockup !== null))
  const worst = rankScreens(gated)
    .slice(0, 5)
    .map((r, i) => `| ${i + 1} | ${r.name} | ${scoreText(r)} | ${r.boundsFailures} |`)
  const complete = gated.filter((r) => r.pwa && r.android).length
  const mockupRows = mockups.map(
    (r) =>
      `| ${r.name} | \`${r.mockup}\`${r.theme === 'light' ? ' (light)' : ''} | ${scoreText(r)} |`
  )
  return `## Android parity report

Full report: the \`parity-report\` artifact, \`index.html\`.

### Screens against the redesign mockup

Reported only. These never fail the job.

${mockupRows.length ? `| Screen | Mockup | Score |\n|---|---|---|\n${mockupRows.join('\n')}` : 'None.'}

### Screens against the PWA, worst five

${complete} of ${gated.length} PWA screens have both captures. A missing capture fails the job.

${worst.length ? `| # | Screen | Score | Bounds failures |\n|---|---|---|---|\n${worst.join('\n')}` : 'None. The redesign mockup covers every screen.'}

### Known parity nits

${KNOWN_NITS.map((nit) => `- **${nit.id}** (${nit.screen}, \`${nit.tag}\`): ${nit.note}`).join('\n') || 'None.'}
`
}
