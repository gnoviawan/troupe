// Mount the annotation overlay bundle in this isolated world. Its globals
// and its outbox stay here; the page shares only the DOM. The bridge nonce
// is a local the bundle closes over, never a window property.
var api = window.__TROUPE_ANNOTATE__;
if (api && typeof api.dispatch === 'function' && typeof api.mounted === 'function' && api.mounted()) return true;
if (!document.body) return false;
window.__TERMUL_TAB_ID__ = p.tabId;
window.__TERMUL_ANNOTATION_MODE__ = true;
if (typeof p.endpoint === 'string' && p.endpoint) {
  window.__TERMUL_AGENTATION_ENDPOINT__ = p.endpoint;
}
var __troupeBridgeNonce = typeof p.nonce === 'string' && p.nonce ? p.nonce : undefined;
