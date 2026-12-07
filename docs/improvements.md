# editing rules and open items

The wishlist is built (keys live in `src/keys.rs`, typing rules in
`src/typing.rs`). What still matters:

Rule across all auto-behaviour (auto-pairs, `==` -> ` >> `, marker spacing,
`/` menu, format keys): conversions only fire on keys he types, never on
paste, `:stage`, Claude cards or text read from RemNote, and never inside
`$...$` or `` `...` ``.

Open:
- **Paste images (`ctrl-v`)**: not built. RemNote's pastes are
  `%LOCAL_FILE%<id>.png` uploads and the SDK has no upload call, so a file
  dropped into `files/` probably never reaches the phone. Options: data: URL
  inline (syncs, bloats the db), local file (desktop only?), an upload host.
- `tab` in normal mode cycles panes; `alt-h` / `alt-l` indent. Switch `tab`?
- No counts inside a line yet (vim `3w`).
- `/code` is inline code: new code blocks are impossible through the plugin
  API.
- Ordered `>>>` cards: `1. ` at the start of an item numbers the card;
  RemNote's `>>1.` syntax isn't added.
- Files pane spacing: three options (A tight, B light, C airy) in
  `~/Documents/claude/m3m0/files-spacing-and-font/compare.html`; B is the
  default until one is picked (`M3M0_MDSPACE=a|b|c` for previews).
- Dot matrix font for titles and headings: options on the same page;
  `M3M0_DISPLAYFONT=path` tries one. The picked font gets bundled.
