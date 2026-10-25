# Changelog

Each section becomes the notes of its release on GitHub (see `.github/workflows/build.yml`).
Older versions: `git log --oneline` and the [releases](https://github.com/dathaf/scratchpad/releases).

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
