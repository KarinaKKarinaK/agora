# Design

How the vespol page and its pictures are meant to look, so a change keeps to it.

## Colour

- Three themes, set as CSS variables on `[data-theme]` in `ui/index.html`: Graphite (near black with green), Navy, and Sand (warm beige, brown ink, clay accent).
- One accent per theme. Green means local or free, yellow means paid or tight, red means too big or loosened. Colour is never the only sign: a word says it too.
- No gradients on the page, no glow, no shadows for depth. Surfaces are told apart by `--fill` and `--fill2`.

## Type

- The name "vespol" is set in mono, semibold and lower case, on the page and in the banner. Titles are Geist, shipped with the page, at 600 and -0.02em.
- Small text that describes or counts (subtitles, times, group names, the legend, message footers) is the system mono at 11px with 0.03em tracking, in lower case.
- Everything people read at length stays in Geist at normal weight.
- Sentence case. No uppercase labels and no numbered steps as decoration.
- The page's policy must allow `font-src 'self'`, or Geist is blocked and the system font shows.

## Words

- A button names the action and its object in two to four words: "Download model", "Save settings".
- Say what would happen before it happens, and what changed after. Never claim success that was not checked.
- Plain words. No slogans.

## Motion

- Ask first whether it should move at all. Things seen many times a day do not.
- One curve, `--ease-out: cubic-bezier(0.23, 1, 0.32, 1)`. Under 300 ms. Only `transform` and `opacity`.
- A press is felt: `scale(0.97)` for 160 ms. Cards settle in once when a tab opens, 40 ms apart, and never on refresh.
- `prefers-reduced-motion` turns all of it off.
- No motion library. A single file with no build step is the rule, and CSS covers what is here.

## Where this comes from

Rules taken from taste-skill (Leonxlnx), Emil Kowalski's design engineering skills, and Impeccable (pbakaus). The README layout borrows from affectUI's.
