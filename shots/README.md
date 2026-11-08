# Shots

Captured with `scripts/shot.ps1`, which reads the gryt-desktop window's own
pixels through `PrintWindow` and touches nothing else on the desktop.

| | |
|---|---|
| `01-chat.png` | A channel: the rail, the Surface header over pill channel rows, a message row at MessageRow.tsx's sizes, and the composer. |
| `02-pins.png` | The pins list, which is PinsButton's popover rows in a panel. |
| `03-search.png` | SearchPanel: the 380px card, the accent-bordered field, and a hit with its match marked in accent-5. |
| `04-settings.png` | The voice engine's own controls. No counterpart in Gryt, whose settings is a modal. |
| `05-member-card.png` | MemberIdentityCard, floating over the layout, with the fingerprint in groups of four. |
| `06-voice.png` | A voice channel: the tile grid from voiceLayout.ts, and MiniControls on the rail. |
| `07-welcome.png` | An empty channel: WelcomeMessage, down to its copy. |

To retake them, run `scripts/restart.sh`, drive the window with
`scripts/gq.mjs`, and capture.
