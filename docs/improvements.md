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
- `enter` on the last bullet of a page inserts a new bullet below it.
- Markdown headings (files pane) get spacing above and below.
- Better way to open an arbitrary file: maybe `o` in the files pane opens a
  fuzzy (fzf-style) file finder.
- Opt-in way to bring a `.md` file's content from the files pane into the
  notes as is. Plain yank/paste doesn't work because the bullets don't line
  up properly, so it needs a proper yank/paste workflow that maps the
  markdown structure onto rems. Retyping stays the default.
- Files pane in general: flashcard decks and `.md` files are cramped and hard
  to scan; needs more breathing room.
- Typing `# ` at the start of a rem makes it a heading: the bullet goes and
  the heading formatting shows live. `backspace` on an empty heading turns
  it back into a plain bullet.
- `ctrl-tab` cycles panes, in insert mode too (`tab` doesn't work there).
- Ordered (`>>>`) cards show their order numbers instead of bullets, to keep
  track of position.
- `yy` also copies to the system clipboard.
- Status dots: some way to tell what each one means (e.g. hover tooltip);
  make them square.
- LaTeX autocomplete like his nvim setup.
- Autocomplete inside code blocks too.
- Bug: `enter` at the end of a bullet sometimes inserts a newline inside the
  bullet instead of making a new one.
- Bug: moving or typing below the bottom of the notes pane doesn't scroll to
  follow the cursor, so new text ends up off screen.
- Bug: `enter` at the end of the last ordered item, onto a new bullet outside
  the card, keeps the new bullet ordered.
- Bug: mouse clicks can desync the highlight from the perceived cursor.
- Check: typing LaTeX without the `$` delimiters seems to wipe the
  backslashes.
- Feature: opt-in Claude lint step on `:w`. Before committing, Claude adds
  links and references and fixes typos, formatting etc. in the staged rems.
- Redesign: dot matrix font.
