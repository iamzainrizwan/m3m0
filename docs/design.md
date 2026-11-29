# design

Decisions and why. If you change one, update this file.

## why

RemNote's desktop app is a laggy webview. Zain wants a native client that does
everything he actually uses, plus things RemNote can't: a graph view, his
module's PDFs next to the notes, Claude's generated flashcards next to his own,
and a Claude chat about the module.

## architecture

```
            reads (snapshot, safe while RemNote runs)
  m3m0  ─────────────────────────────────────────▶  ~/remnote/<kb>/remnote.db
   │ ▲                                                      ▲
   │ │ ws://127.0.0.1:47830 (m3m0 is the server)            │ writes + sync stamps
   ▼ │                                                      │
  plugin (inside RemNote, loaded from http://localhost:47831) ──▶ RemNote cloud ──▶ phone
```

- **RemNote stays installed as the sync engine** and runs hidden. Its sync only
  exists inside its app; there's no public sync API. m3m0 starts it when needed (commit, review, `:remnote`).
- **Reads** go straight to SQLite through a snapshot (backup API), as
  `uni-git/_tools/remnote.py` already did. Never blocks or disturbs RemNote.
- **Writes** go through a RemNote plugin over a localhost websocket, so RemNote
  writes the per-field sync stamps itself. Direct SQLite writes (rules in
  `docs/remnote-storage.md`) are the fallback, only with RemNote closed.
- **The plugin is served by m3m0** on localhost and loaded through RemNote's
  "Develop from localhost". RemNote probably can't install an unpublished
  plugin from a zip, and the plugin only matters while m3m0 runs anyway.

## edits: git-like changesets

Git-like because writing to the RemNote database is risky.

- Edits stage into a changeset (shown as a diff); a commit applies it in one
  go through the bridge.
- Both: one-key "stage, show diff, apply" and real history (log of commits,
  revert = apply the inverse changeset). Store before/after per op.
- Conflicts with phone edits: **commit wins**. (RemNote merges per field by the
  newer `,u` stamp, which a fresh commit always has.)
- Doesn't need to work with the RemNote UI open; m3m0 replaces it.

## editor

- Outliner (bullets, indent, collapse), vim keys, rendered when the cursor is
  elsewhere and raw only on the focused bullet (per-block live preview).
- One vim model across every pane (cursor, NORMAL / INSERT / VISUAL):
  `docs/vim.md`.
- Must support: LaTeX, images, cloze, `::` `;;` `>>` `<>` `>>>` cards,
  `[[references]]`, headings, inline code, and longer code blocks.
- LaTeX renders inline and should look like KaTeX, "so it looks the same here
  and on the phone". → RaTeX (`docs/spikes.md`).

## graph

Own model (not remnote_vault.py's). Nodes: pages
(weeks), terms (`::` concepts) and anything [[referenced]]. Edges: term ->
its page, and every [[ref]] from where it's used -> its target, weighted.
Look: dot-matrix squares (pages hollow white, terms grey sized by citations),
cross-module links red, module names dim over their clusters; gravity pulls
each module to its own spot so modules form islands. Keyboard: hjkl
directional select, tab walks links, / search, L local, f module filter.

## flashcards

- His cards next to that week's Claude deck
  (`uni-git/<module>/revision/week-NN-flashcards.md`), gaps highlighted both
  ways, "stage into my notes" for a Claude card.
- Keybind to link the rem under the cursor to a Claude card.
- Review: RemNote's **default** scheduler (his setting), rebuilt from card
  history, written back through the bridge (`Card.updateCardRepetitionStatus`).
  Less important; he mostly reviews on his phone.

## claude chat

- Shells out to `claude -p` (his plan, no API key), prompt on stdin,
  `--setting-sources ""` so his Discord/screensaver hooks don't fire.
- Context: the whole module (`uni-git/<module>`) plus the current note and
  week's PDFs.
- May answer questions and edit Claude's own material (`<module>/revision/`),
  never his rems.

## week files pane

Not just PDFs: every file for the open week. A week file is
anything under a `week-NN` folder or named `week-NN*`, plus that week's
lgt/sgt sheets; module-wide PDFs are listed after. The pane opens on the
week's README, whose links are followable (click, or `f` + hint letter;
`b` goes back), so the list (`o`) is rarely needed. Renderers: hayro for
PDFs, quiz JSON (answers + explanations from `data/answers/*/` on `a`),
markdown, JSON, images, text. Quiz strings are LaTeX text mode outside
`$...$` and go through `files::latex_text`.

## mapping rems to uni-git

A RemNote module rem (`FC2`) maps to the uni-git folder (`fc2`) by lowercased
name; `Week N - …` maps to `week-NN`. An override file covers mismatches.

A module is a top-level rem with `Week…` children, plus modules made in m3m0
(tree `O`, kept in config's `modules` so they list while empty). Weeks are
found by name everywhere (`kb::is_week`), so renaming (tree `r`, or the title
banner above the notes) keeps `Week <number>` and refuses a number already
taken. A module with no uni-git folder hides the week files, Claude cards and
chat.

## platform

- Rust + egui ("Rust would be interesting"). Not Tauri (that's a webview again).
- Rice look; own titlebar; app icon from the logo glyphs.
- Target screen: 14" laptop, 2560x1600 at 1.5x. Keyboard-first everywhere.

## which database

`~/remnote/remnote-<id>/remnote.db`; the id looks like the knowledge base id
(stable unless he makes a new KB). Default = largest db found; `:db` lists all
and saves the pick. If RemNote moves storage, read how its app JS opens the DB
(that's how remnote.py's notes were reverse-read) and add the path to
`kb::find_dbs`.

## aliased refs

`[[Linear Program|LP]]` points at "Linear Program" but reads "LP" ("so a
reference to LP doesn't expand to Linear Programming"). Stored the RemNote
way: the ref carries `aliasId`, an alias rem under the target, so it reads the
same on the phone. Typed in m3m0, the ref holds `aliasText` until `:w`, which
calls the bridge's `alias` op (`getOrCreateAliasWithText`, reuses an equal
alias). RemNote keeps aliases on the target rem, not as rems:
`doc.al = [{aliasId, alias: <rich text>}]`. The SDK hands
the alias back without its id, so the commit reads the id off `al` in a fresh
snapshot. `Kb::name` resolves alias ids through `Kb::aliases`.
