# spikes

`spikes/math/` and `spikes/pdf/` hold the phase 0 experiments; these are the
conclusions.

## math rendering: RaTeX

RaTeX is a Rust port of KaTeX's layout with KaTeX's own fonts, so it matches
the phone. 0/44 failures on real snippets, 0.30 ms per expression, +6.8 MB
embedded fonts. Rejected: mathjax-svg-rs + resvg (11/44 failures on
`\mathsf` `\mathbb` `\mathcal` `\vec`, 16 ms per expression, +16 MB).

Crates `ratex-parser`, `ratex-layout`, `ratex-types`, `ratex-render`
(`embed-fonts`), all pinned `=0.1.16`. Pipeline: `parse` -> `layout`
(`LayoutOptions::with_color`) -> `validate_layout` -> `to_display_list` ->
`render_to_png` (decode to RGBA for an egui texture; cache per expression and
zoom). Wrap in `catch_unwind`: odd input shouldn't take the app down.

## pdf rendering: hayro

Pure Rust (no libpdfium download); every test PDF (up to 123 pages) rendered
correctly, 2-90 ms per page at 1600 px wide. Limits: no encrypted PDFs, no
blending/knockout groups, rasterises only (PDF text search would need a
separate extractor). Fallback if it breaks on something: pdfium-render with a
prebuilt libpdfium.

API: `Pdf::new(bytes)`, `pdf.pages()`, `render(page, &RenderCache,
&InterpreterSettings, &RenderSettings, &PixmapSettings { x_scale, y_scale,
bg_color })` -> pixmap (`into_png`, or its RGBA data for egui). Reuse one
`RenderCache` per document.

## bridge

See `docs/bridge.md`.
