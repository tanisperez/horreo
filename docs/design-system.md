# Design system

The design lives in an [Artifact](https://claude.ai/artifact/Eqd17y49KDzsraMJuZRj8M). Visual changes
start there, and the live page is read before writing code. This page holds what the code needs.

## Rules

- Colors only from `cx.palette()`. The themes come from telaio; **Blue Moon** is the default one.
- Sizes only from `telaio_ui::metrics` and `theme/metrics.rs`. A number in a view is a mistake.
- Every control has a hover and an active state, and every region that can overflow scrolls.
- One folder shows no tabs. They appear from the second one on.
- There is no split panel: two tabs or two windows do its work.

## Sizes

| Part | Size |
| --- | --- |
| Title bar | 40 |
| Its buttons on the right | 8 between them, 12 after the views |
| Side bar | 216, from 168 to 360 |
| Status bar | 30 |
| Window that chooses files for another program | 1040 x 668 |
| Its bar, in place of the status bar | 59, and 40 more with the choices of the program |
| List row, list header | 30, 32 |
| Column | 212, from 120 to 640 |
| Columns of the list | at least 72, and 140 for the name |
| Field of a name | 24, in rows of 26 and 30 |
| Icons | 68 by default, from 40 to 160 |

A cell of the icon view is the icon plus 56 wide and plus 58 tall, room for two lines of name.

## Icons

- **The app:** a white folder with the arrow to enter it, on a blue tile
  (`packaging/icons/horreo.svg`). The PNG files and `horreo.ico` come from it.
- **Folders** take the accent of the theme. A setting turns it off and leaves them blue.
- **Files** are a page with the extension, in the color of its kind. Pictures show themselves.

## Dialogs

A dialog with a fixed height is centered. One as tall as its content uses
`ModalPlacement::DEFAULT`, a tenth from the top: centered, it would start in the middle of the window.
