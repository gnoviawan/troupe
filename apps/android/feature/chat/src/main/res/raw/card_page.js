// Runs first in a card's page: tells the app how tall the page is and when it needs a finger for
// itself, and brings the page what the app says. All of it goes over a port only this document
// holds, so another page that takes its place in the frame hears nothing.
;(() => {
  const { port1: app, port2 } = new MessageChannel()
  parent.postMessage({ card: 'start' }, '*', [port2])
  const tell = (message) => app.postMessage(message)
  addEventListener('pagehide', () => tell({ card: 'left' }))
  let told = 0
  // A page a little taller than its frame grows with it for ever, so growth stops until a press.
  let growths = 0
  const measure = () => {
    if (!innerHeight) return
    const height = Math.ceil(document.documentElement.getBoundingClientRect().height)
    if (Math.abs(height - told) <= 1 || (height > told && ++growths > 12)) return
    told = height
    tell({ card: 'height', height })
  }
  for (const press of ['pointerdown', 'keydown']) addEventListener(press, () => (growths = 0), true)
  addEventListener('load', measure)
  new ResizeObserver(measure).observe(document.documentElement)

  // The chat scrolls under a finger unless the page says at once that it wants it: for a part that
  // scrolls, one that is dragged, or a page that is short on the screen and longer than its frame.
  const wants = (target) => {
    const page = document.documentElement
    for (let e = target; e instanceof Element && e !== page; e = e.parentElement) {
      const { overflowY, touchAction } = getComputedStyle(e)
      if (touchAction === 'none' || touchAction === 'pan-x') return true
      if (/auto|scroll/.test(overflowY) && e.scrollHeight > e.clientHeight + 1) return true
    }
    return page.scrollHeight > innerHeight + 1 && innerHeight < screen.height * 0.6
  }
  addEventListener('touchstart', (event) => {
    // The page's own listeners come after this one, and may still keep it for themselves.
    setTimeout(() => (event.defaultPrevented || wants(event.target)) && tell({ card: 'hold' }))
  })

  app.addEventListener('message', ({ data }) => {
    if (data.card === 'scheme') document.documentElement.style.colorScheme = data.scheme
    else dispatchEvent(new MessageEvent('message', { data, source: parent }))
  })
  // What the app said before waits until the page's own script listens.
  addEventListener('load', () => app.start())
  // A link would swap the page for another; one inside it scrolls.
  addEventListener('click', (e) => {
    const link = e.target?.closest?.('a[href], area[href]')
    if (!link) return
    e.preventDefault()
    const href = link.getAttribute('href')
    if (href.startsWith('#')) document.getElementById(href.slice(1))?.scrollIntoView()
  })
})()
