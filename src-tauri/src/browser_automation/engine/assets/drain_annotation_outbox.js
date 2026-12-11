// The overlay keeps its host outbox in this isolated world's own state;
// nothing about it is in the DOM the page shares.
var api = window.__TROUPE_ANNOTATE__;
if (!api || typeof api.drain !== 'function') return [];
var drained = api.drain();
return Array.isArray(drained) ? drained : [];
