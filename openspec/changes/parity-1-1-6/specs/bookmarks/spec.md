## MODIFIED Requirements

### Requirement: Setting and removing
`b` SHALL set a bookmark on an unmarked page (or screen) and remove every bookmark on a marked one, without a menu or a
question. A click in the top margin of the window from 44 px left of the text column's right edge to the window's right
edge (the ribbon's corner) SHALL do the same, unless it falls on a note marker or link, before the click zones that
turn pages. In "Scroll" a click on a ribbon (`The ribbon`) SHALL remove its line's bookmarks, before the corner. On the end page of the book `b` does nothing. On macOS, Go → Bookmark (`⌘D`) does what `b`
does.

#### Scenario: Setting a bookmark
- **WHEN** the reader presses `b` on a page without a bookmark
- **THEN** the ribbon drops onto the page and the page does not turn

#### Scenario: Removing it
- **WHEN** the reader presses `b` again on the same page
- **THEN** the ribbon goes up and the bookmark is gone from the list

### Requirement: The ribbon
A marked page SHALL show a ribbon as in the Android app: 16 px wide, hanging 44 px from the top edge of the window,
with a swallowtail end 9 px deep, in the right margin next to the text column (its centre at most 40 px from the text,
in the middle of a narrower margin), bordeaux `#8E2F2A` on light themes and `#B5483F` on dark ones (Dark, Wave,
Forest), with a soft shadow. Setting a bookmark SHALL drop the ribbon from above with a small bounce (a spring with
damping ratio 0.5 and stiffness 280 per second squared, Android's); removing it SHALL take it up in 200 ms. A ribbon
on a page turned to SHALL be there already and slide with its page. Nothing SHALL be drawn while the ribbon does not move.

In "Scroll" a ribbon SHALL hang from every marked line on screen and move with the text. It comes out of a slot at the
top of the line: a thin lens, 3 px wider than the ribbon on each side, with a shade 4 px high on the ribbon below it and
nothing of the ribbon above it. The ribbon SHALL lie wholly in the right margin: 16 px wide, in a narrower margin the
margin less 4 px, at least 8 px. Setting a bookmark SHALL slide it out in 260 ms, removing it back in 200 ms, both
without a bounce; the slot fades with it. A click from 20 px left of the ribbon's centre to the window's right edge,
from the slot to 4 px below the tail, SHALL remove the line's bookmarks without opening the menu.

#### Scenario: Turning to a marked page
- **WHEN** the reader turns to a page with a bookmark
- **THEN** the ribbon slides in with the page, without dropping

#### Scenario: Idle
- **WHEN** a marked page is shown and nothing moves
- **THEN** no frames are drawn

#### Scenario: Scrolling past a bookmark
- **WHEN** the reader sets a bookmark in "Scroll" and scrolls on by three lines
- **THEN** the ribbon goes up with its line and leaves the window with it

#### Scenario: A click on the ribbon
- **WHEN** the reader clicks a ribbon in the middle of the window in "Scroll"
- **THEN** it slides back into its slot, the bookmark is gone from the list, and the text does not move
