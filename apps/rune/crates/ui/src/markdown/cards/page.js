// Runs first in a card's page: tells the app how tall the page is, passes on the scrolling the
// page has no use for, and brings the page what the app says. All of it goes over a port only this
// document holds, so another page that takes its place in the frame hears nothing.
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

  const moves = (box, dy) =>
    dy < 0 ? box.scrollTop > 0 : box.scrollTop + box.clientHeight < box.scrollHeight - 1
  const keeps = (target, dy) => {
    for (
      let e = target;
      e instanceof Element && e !== document.documentElement;
      e = e.parentElement
    ) {
      if (/auto|scroll/.test(getComputedStyle(e).overflowY) && moves(e, dy)) return true
    }
    return moves(document.documentElement, dy)
  }
  const pass = (event, x, y, dx, dy) => {
    if (keeps(event.target, dy)) return
    // The page's own listeners come after this one, and may still keep it for themselves.
    setTimeout(() => event.defaultPrevented || tell({ card: 'scroll', x, y, dx, dy }))
  }
  addEventListener('wheel', (e) => {
    const line = e.deltaMode === 1 ? 16 : 1
    pass(e, e.clientX, e.clientY, e.deltaX * line, e.deltaY * line)
  })
  let finger = null
  addEventListener('touchstart', (e) => (finger = e.touches.length === 1 ? e.touches[0] : null))
  addEventListener('touchmove', (e) => {
    const now = e.touches[0]
    if (finger && e.touches.length === 1)
      pass(e, now.clientX, now.clientY, finger.clientX - now.clientX, finger.clientY - now.clientY)
    finger = now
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
