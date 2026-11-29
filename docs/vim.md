# vim model

Every pane has a cursor, and the mode is the same idea everywhere: NORMAL to
move, INSERT to type, VISUAL / V-LINE to select. The status pill shows only
the mode; the pane name sits next to it (`NORMAL  notes`). A pane that isn't
focused keeps its cursor drawn, dimmed, so you can see where you'll land.

| pane | cursor | normal | visual | insert |
|---|---|---|---|---|
| notes | bullet + char | yes | `v` in the bullet, `V` over bullets | yes |
| chat | caret in the input box | yes (esc) | `v` in the box | yes (default) |
| files: md / text / json | line + char, read-only | yes | `v` chars, `V` lines | no |
| files: quiz | the question | yes | no | no |
| files: pdf | the page (indicator, bottom right) | yes | no | no |
| sidebar | the row | yes | no | no |
| graph | the selected node | yes | no | no |
| cards | the selected card | yes | no | no |
| review | the card being reviewed | yes | no | no |

## notes

One NORMAL mode, not two. The cursor bullet always shows its source (deck
syntax) with a block cursor on a char; every other bullet is rendered (live
preview per bullet, `docs/design.md`).

- Inside the bullet: `h l w b e W B E 0 ^ $ f t F T`, counts, operators
  `d c y` + motion / text object, `x X s S D C r ~`, `i a I A`, `v`.
- Across bullets: `j k`, `gg G`, `ctrl-d ctrl-u` move the cursor bullet and
  keep the column (vim's sticky column).
- Bullets are vim's lines: `dd` deletes the bullet (and children), `yy`
  yanks it, `p P` paste bullets after a linewise yank and text after a
  charwise one, `cc` clears the text, `o O` open a bullet, `J` joins, `>> <<`,
  `V` selects bullets.
- Tree moves that used to be `h` / `l`: `H` parent bullet, `L` first child.
  `enter` folds. `ctrl-h` focuses the sidebar.
- Changes to the text are staged when the cursor leaves the bullet (or on any
  bullet-level command, `:w`, quit). Moving alone never stages anything.
- `u` undoes text changes in the cursor bullet first, then staged changes.
- `esc` in NORMAL cancels a pending operator; it never leaves the pane.
- While a commit is in flight, the notes are read-only (row cursor only).

## chat

The input box is a one-buffer vim line. Focusing the chat starts in INSERT
(typing goes straight in). `esc` gives NORMAL in the box: the same motions and
operators as a bullet; `i a I A` type again, `enter` sends, `j k` /
`ctrl-d ctrl-u` scroll the conversation, `dd` clears the box, `yy` yanks it,
`esc` again goes back to the notes.

## files

Text-like files (markdown, plain text, code, json) get a read-only cursor over
their source lines: the cursor line shows its source with a block cursor,
the rest stay rendered. `j k h l w b e 0 ^ $ gg G ctrl-d ctrl-u`, `v` / `V`
select, `y` yanks into the same register as the notes (so `p` in a bullet or
the chat box pastes it) and the system clipboard. `f` stays link hints,
`J K` page, `backspace` goes back after following a link (`b` is the word
motion here), `ctrl-l` / `tab` leave the pane. Clicking a line puts the
cursor there. Quizzes: `j k` move between questions, `yy` yanks the question.
PDFs keep page scrolling, `b` back and `h` to the notes; the page indicator
is their cursor.
