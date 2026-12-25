# Vendored openui-lang

`openui-lang` 0.1.1 from crates.io (<https://github.com/wenod/openui-lang>, MIT): the parser and
evaluator for the OpenUI Lang programs that `crates/ui/src/markdown/cards` draws. It has three
changes. Two keep the web bundle inside its budget (`scripts/rune/web-size.mjs`): with the published
crate, `app_bg.wasm` was 11,489,232 B as Brotli, over the 11,400,000 B budget and 549,293 B more than
on `dev` (#3479).

## The changes

- `src/builtins.rs`, `collate`: `@Sort` compares text with a short rule on `icu_normalizer`, which
  Rune already links, instead of `icu_collator`, which brings sorting data for every language.
- `use regex::Regex` is `use regex_lite::Regex` in `source.rs`, `message.rs`, `rules.rs` and
  `library.rs`. The web build already links `regex-lite` and had no `regex`. The patterns are the
  same; `\s` and `\w` match ASCII only.
- `src/runtime.rs`, `Runtime::functions`: the host's implementation of the library's own functions.
  The published `Runtime` answers every one with an error, so `@Format(1)` gives null.

`Cargo.toml` is written for this folder. The upstream tests, fixtures and examples are left out, so
the conformance suite does not run on this copy. Every other file is byte for byte the published
one. Check from the Troupe root, with `CRATE` set to the unpacked 0.1.1 crate:

```sh
git diff --no-index --stat "$CRATE/src" apps/rune/vendor/openui-lang/src
```

## When to drop it

When a release makes both dependencies optional and lets a `Runtime` run library functions: point `crates/ui/Cargo.toml` at it and delete this
folder.
