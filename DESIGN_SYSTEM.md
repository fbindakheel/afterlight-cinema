# Design system
**Idea:** the last light off a screen. One lit edge (`.lit`) marks what is live. Nothing else glows.

- **Ground** `#000` (OLED) or `#111016`; raised `#0c0b11`; lift `#16141e`; line `#24212f`.
- **Accent** violet `#9a8cff` (also indigo, blue, ember). **Live** amber `#f2b36b`: playing, waiting. **Good** `#7fd1a6`, **Bad** `#f0808c`.
- **Type** Hanken Grotesk; Arabic in Readex Pro. 12 / 13.5 / 15, then 18–36 for titles. Tabular figures for time and sizes.
- **Radius** 5 / 7 / 10. **Motion** 100–150 ms, never blocking; off with *Reduce motion* or the Windows setting.
- **Direction** user text is `dir="auto"`; lists keep one left edge.
- **Artwork** comes from the film itself; without it, a quiet plate with the title. No stock placeholders.
- **Words** plain and specific: say what happened and what to do. Buttons say what they do.

Tokens: `apps/desktop/src/styles.css`. Primitives: `src/components/ui.tsx`.

Passes done: layout and type; states, menus and keys; live/room/subtitle polish. Checked at 1440×900. **Not checked:** 4K, ultrawide, high-DPI scaling, a real OLED panel.
