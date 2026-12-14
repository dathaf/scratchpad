# Changelog

Each section becomes the notes of its release on GitHub (see `.github/workflows/build.yml`).
Older versions: `git log --oneline` and the [releases](https://github.com/dathaf/scratchpad/releases).

## 2.3p

More Markdown, a few tools for lines and numbers, and two helpers in the menu.

### Markdown

- **Struck through:** `~~text~~` is crossed out and dimmed.
- **Numbered lists:** after `1. item`, `Enter` continues with `2. `; `Enter` on an empty item
  ends the list (also works with `1) `).
- **Quotes:** a line starting with `> ` is dimmed and gets a bar in the margin; `Enter` continues
  the quote.

### Tools

- **`F5`** inserts the date and time.
- **`F9`** sorts the selected lines (ignoring case, numbers by value: 9 before 10); pressed
  again, it turns them around.
- **`Ctrl` + `Shift` + `U`** turns the selection into capitals, and back into small letters.
- **Calculating:** type `=` behind a calculation at the end of a line (`12*3+4 =`) and the result
  is added. `+ - * / ^`, brackets and a decimal point or comma work; `Ctrl` + `Z` takes the
  result away again. Can be switched off in the menu ("Calculate with =").
- The three new commands are in the right-click menu too.

### Menu

- **"Restore a backup …"** lists the daily copies of the last 10 days and brings one back with a
  click. The current note is kept as a copy next to it first, and `Ctrl` + `Z` undoes the step.
- **"Reset window"** puts the window back to its first size in the middle of the main screen,
  also from the notification-area menu if the window got lost off-screen.

### Liquid look

Refined against measurements of a current desktop glass interface, in the dark and the light theme:

- Round window buttons: the measured colours per theme without the darker ring, a touch lighter
  towards the bottom, a little further apart.
- With round buttons the title sits beside them instead of in the middle, and is quieter.
- The window rim is one even line on all sides in the dark theme.
- Menu: rows 24 instead of 26 high, separators a little clearer; glass edges are bright along
  top and bottom and almost bare at the sides. The light menu surface is a little denser.
- Info card: smaller icon, bolder name, version in the text colour.

### Animations follow the screen

- Animated typing and the fades of buttons and panels are now drawn in step with the screen
  instead of on a fixed 15 ms timer: one frame per refresh, so 240 frames a second on a 240 Hz
  screen (before: about 64 everywhere) and an even 60 on a 60 Hz screen.
- On a slower screen animated typing lasts longer, so it gets enough frames to be seen: a letter
  fades in within 0.16 s at 240 Hz and above, 0.21 s at 120 Hz and 0.28 s at 60 Hz, and the caret
  glides correspondingly softer.
- The cost: while an animation runs the window is drawn once per refresh (about 1.5 ms each). With
  animated typing off, a keystroke costs the same as before.

### Speed

- Typing, caret movement and drawing cost the same as in 2.2p (100 KB note: a keystroke about
  0.2 ms, a caret key about 0.03 ms, a repaint about 0.8 ms; the differences between the two
  versions are smaller than the scatter between runs). Memory use is unchanged.
- The Liquid refinements cost nothing measurable either (repaint with glass 1.3 to 2.0 ms before
  and after, three alternating runs).
- The exe grew from 556 KB to 642 KB, mostly for the calculator's number handling.

## 2.2p

A new look for the **Liquid** backdrop, closer to today's glass interfaces, and optional
animated typing.

### Liquid glass

- The window has a curved glass rim that catches the light, and a **glass colour** of your choice
  (menu: "Glass colour").
- Real frosted glass: the find bar, the menu and the dialogs blur what lies behind them.
- The **find bar** floats as a capsule centred over the text and glides in; the text no longer
  moves when it opens.
- The **settings menu** is made of glass, with lighter separators and a rounded highlight.
- **About** is now a small dialog with the app icon, the version and an OK button.
- The **scrollbar** is a thin overlay that appears while you scroll and fades out a second later.
- The round window buttons are glass too and merge when the pointer comes near; panels fade in.
- Flatter overall, with light shadows and quiet edges.

### Animated typing

- New menu row **"Animated typing"** (off by default): new letters fade in within 0.16 s and the
  caret glides to its new place with a slight spring.

### Speed

- With animated typing off, typing and drawing cost the same as in 2.1p.
- With it on, a repaint takes about 1.4 ms in a 100 KB note while letters are fading in.
- Liquid's frosted glass redraws the whole window: with the find bar open, a repaint takes about
  3 ms.
