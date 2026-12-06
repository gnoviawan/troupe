
api = window.__TROUPE_ANNOTATE__;
return Boolean(api && typeof api.dispatch === 'function' && typeof api.mounted === 'function' && api.mounted());
