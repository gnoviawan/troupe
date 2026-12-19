/**
 * Renders the parity report: `index.html` with one row per screen (PWA,
 * Android, diff, score, bounds table) and the known nits, and the markdown job
 * summary that lists the worst five screens.
 */

import { type BoundsRow, type ScreenResult, TOLERANCE_DP } from './compare'
import { KNOWN_NITS } from './screens'

const esc = (text: string) =>
  text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

const fmt = (n: number) => (Number.isInteger(n) ? String(n) : n.toFixed(1))

export function scoreText(result: ScreenResult): string {
  if (!result.pwa || !result.android) {
    const missing = [!result.pwa && 'PWA', !result.android && 'Android']
      .filter(Boolean)
      .join(' and ')
    return `missing ${missing} capture`
  }
  return `${result.pixel ? result.pixel.score.toFixed(1) : '?'}%`
}

/** Worst first: a missing capture, then the most bounds failures, then the lowest pixel score. */
export function rankScreens(results: ScreenResult[]): ScreenResult[] {
  const complete = (r: ScreenResult) => Number(r.pwa && r.android)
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

export function renderReport(results: ScreenResult[], meta = ''): string {
  const ranked = rankScreens(results)
  const rows = results
    .map(
      (r) => `<section class="screen" id="${r.name}">
  <h2>${esc(r.name)} <span class="score" data-score="${r.pixel?.score ?? ''}">${scoreText(r)}</span> <span class="fails">${r.boundsFailures} bounds failure${r.boundsFailures === 1 ? '' : 's'}</span></h2>
  <p class="muted">${esc(r.title)}. Theme ${r.theme}.${r.pixel?.sizeNote ? ` ${esc(r.pixel.sizeNote)}.` : ''}</p>
  ${nitsFor(r.name)}
  <div class="shots">
    <figure><figcaption>PWA</figcaption>${image(r.pwa ? `${r.name}.pwa.png` : null, `${r.name} PWA`)}</figure>
    <figure><figcaption>Android</figcaption>${image(r.android ? `${r.name}.android.png` : null, `${r.name} Android`)}</figure>
    <figure><figcaption>Diff (red differs)</figcaption>${image(r.pixel ? `${r.name}.diff.png` : null, `${r.name} diff`)}</figure>
  </div>
  ${boundsTable(r.bounds)}
</section>`
    )
    .join('\n')
  const index = ranked
    .map(
      (r) =>
        `<tr><td><a href="#${r.name}">${esc(r.name)}</a></td><td>${scoreText(r)}</td><td>${r.boundsFailures}</td></tr>`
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
<p class="muted">PWA (React client, 412&times;915) against Android (Roborazzi, 412&times;915 dp at xxhdpi), one fixture (<code>tools/parity-android/fixture.json</code>). Score: share of pixels that match perceptually. Bounds match within ${TOLERANCE_DP} dp on every edge.${meta ? ` ${esc(meta)}` : ''}</p>
<h2>Screens, worst first</h2>
<table><thead><tr><th>Screen</th><th>Score</th><th>Bounds failures</th></tr></thead><tbody>
${index}
</tbody></table>
<h2>Known parity nits</h2>
${nits ? `<ul>\n${nits}\n</ul>` : '<p class="muted">None.</p>'}
${rows}
</body></html>
`
}

export function renderSummary(results: ScreenResult[]): string {
  const worst = rankScreens(results).slice(0, 5)
  const lines = worst.map(
    (r, i) => `| ${i + 1} | ${r.name} | ${scoreText(r)} | ${r.boundsFailures} |`
  )
  const complete = results.filter((r) => r.pwa && r.android).length
  return `## Android parity report

${complete} of ${results.length} screens have both captures. Full report: the \`parity-report\` artifact, \`index.html\`.

### Worst five screens

| # | Screen | Score | Bounds failures |
|---|---|---|---|
${lines.join('\n')}

### Known parity nits

${KNOWN_NITS.map((nit) => `- **${nit.id}** (${nit.screen}, \`${nit.tag}\`): ${nit.note}`).join('\n') || 'None.'}
`
}
