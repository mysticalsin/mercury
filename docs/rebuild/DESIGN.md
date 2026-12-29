# Design

The reference layout and motion in Mercury’s black and gray. Colours were sampled from the owner’s 0.2.0 screenshot. Durations were measured from the owner’s screen recordings.

## Colours

Sampled from the 0.2.0 screenshot. Text contrast on black must be at least 4.5:1.

| Token | Value | Used for |
|---|---|---|
| `bg` | `#000000` | Window, rail, lists |
| `surface-1` | `#101010` | Composer, buttons |
| `surface-2` | `#1a1a1a` | Avatars, selected rows |
| `surface-3` | `#202020` | Raised controls, menus |
| `line-soft` | `#1b1b1b` | Column dividers |
| `line` | `#292929` | Borders, rules |
| `ink` | `#f7f7f7` | Titles, body |
| `ink-2` | `#aaaaaa` | Secondary text |
| `ink-3` | `#919191` | Captions |
| `logo-tile`, `logo-lime`, `logo-orange` | `#16232a`, `#c7df4e`, `#ff9a62` | The logo only |

Status colours (error, success, warning) appear only on status. One stylesheet defines the tokens and no other file contains a raw colour.

## Motion

Measured from the recordings, plus or minus 17 ms.

| Event | Rule |
|---|---|
| Panel opens | Layout in one frame, content fades 110 to 210 ms, ease-out |
| Anything closes | One frame, no exit animation |
| Menu opens | 100 to 140 ms, fade, scale from 0.97 |
| Dialog opens | 140 to 230 ms, fade, scale from 0.98 |
| Side sheet opens | 190 to 220 ms, fade, 10 to 12 px from the right |
| Rail section changes | 130 to 180 ms fade |
| Message sent | Bubble shown and chat at the bottom within two frames |
| Reduce Motion | Everything above becomes instant. The brain shows a still frame, never a blank |

## The brain

The repo draws its brain as coloured dots on a 2D canvas. The 0.2.0 screenshot shows a different one: a glowing monochrome surface. Mercury ships the 0.2.0 look and keeps every interaction the repo has today: drag to orbit, zoom, hover, select, search highlight and drop to add. Rotation is timed by the clock, because today it speeds up on faster screens.

## Dictation rules

| Topic | Rule |
|---|---|
| Trigger | Hold to talk. Tap to start, tap again to stop. Another key during a hold cancels |
| Hold threshold | 250 ms |
| Length | A 30 second hold is kept in full. Tap mode runs until stopped |
| Result | Pasted at the cursor. If that fails, it stays on the clipboard with a notice |
| Clipboard | Restored afterwards, unless it changed meanwhile |
| Rewriting | If the model fails or is slow, the raw transcript is used |
| Silence | Produces nothing |
| Audio | Never written to disk unencrypted |

