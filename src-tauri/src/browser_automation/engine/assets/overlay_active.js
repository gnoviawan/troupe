// Switch the Iris agent overlay (agent_overlay.js) on or off. DOM events
// reach every script world, so the overlay's main-world listener hears this
// isolated-world dispatch and runs before it returns: the count it reports
// is the state the switch left. Page script can send the same events
// (accepted: the overlay is decoration, the trusted indicators live
// outside the page).
var type = p.active ? 'termul-agent-overlay-on' : 'termul-agent-overlay-off';
dispatchOf(document, new Event(type));
var root = docElOf(document);
var found = root ? QSA[1](root, ':scope > termul-agent-overlay').length : 0;
return { ok: true, found: found };
