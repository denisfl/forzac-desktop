## MODIFIED Requirements

### Requirement: Links and the way back
A link to a note SHALL open the note. A link to a short place in the book — a target within one chapter of at most
3 blocks and 600 characters of text, such as a figure with its caption, a table or a paragraph — SHALL open those
blocks in the note sheet (`Notes`), typeset like the book, and the page stays. A link to any other place SHALL go to
the page where the target starts. A link outside the book opens in the default browser. Every jump (a link, a
contents entry, a bookmark, a highlight, a search match, the slider) farther than the neighbouring page — in a spread
the neighbouring pair of pages, in "Scroll" one window's height — SHALL remember where it started: `Ctrl+O` returns to the place before the last jump,
repeatedly, up to 50 places. A nearer jump SHALL leave the pill
and the remembered places as they were. After such a jump a pill "← Back · Ctrl+O" (on macOS "← Back · ⌃O") SHALL show over the foot
of the page, in the ink with the paper's colour for its text, as the Android pill; a click on it does what `Ctrl+O`
does. The pill SHALL go when the reader returns, or turns or scrolls two pages (in "Scroll" two screens) away from
where the jump arrived; the remembered places stay for `Ctrl+O`.

#### Scenario: Following a cross-reference
- **WHEN** the reader follows "see Chapter 10" from page 5 of chapter 1 and then presses `Ctrl+O`
- **THEN** the book shows chapter 10 with the pill, then page 5 of chapter 1 again, without the pill

#### Scenario: A link to a figure
- **WHEN** the reader opens a link "Figure 2-1" whose target is an image with a one-line caption
- **THEN** the note sheet shows the image and the caption, and `Esc` returns to the unchanged page

#### Scenario: Staying to read
- **WHEN** after following a link the reader turns two pages forward
- **THEN** the pill is gone, and `Ctrl+O` still returns to where the link was

#### Scenario: A bookmark on the next page
- **WHEN** the reader on page 40 opens a bookmark on page 41 from the contents panel
- **THEN** page 41 shows without the pill
