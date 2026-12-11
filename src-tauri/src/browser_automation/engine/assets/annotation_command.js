// One typed command for the overlay mounted in this isolated world.
var api = window.__TROUPE_ANNOTATE__;
if (!p.command || !(api && typeof api.dispatch === 'function' && typeof api.mounted === 'function' && api.mounted())) return false;
api.dispatch(p.command);
return true;
