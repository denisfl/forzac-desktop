## ADDED Requirements

### Requirement: Starting to read aloud
A book window SHALL offer "Read aloud" ("Читать вслух") when the book is a text book (not a PDF, not a picture book)
and its language has a voice (`voices`): a button with the Android app's headphones icon in the menu's top bar, beside
Search, and the key `a`. The book's language SHALL be the one the core already uses for hyphenation (the book's own
language, or the one detected from its text). Starting SHALL read from the first sentence that begins on the page shown
(in "Scroll", on the screen; in a spread, on the left page); when no sentence begins there, from the sentence that
continues onto it. When the voice is downloaded and loaded, the first sound SHALL come within 1.5 s of the press on the
M1 MacBook Pro and the Raspberry Pi 5; a cold load (the networks read from disk) SHALL take at most 3 s more and show
"Preparing the voice…" in the player meanwhile. A book in a language with no voice SHALL have neither the button nor
the key; `a` SHALL then do nothing.

#### Scenario: Reading from the page
- **WHEN** the reader is on page 37 of a Russian book whose voice is downloaded and presses `a`
- **THEN** the first sentence that begins on page 37 is highlighted and read, and the player appears at the foot of
  the page

#### Scenario: A book in German
- **WHEN** the reader opens the menu in a German book
- **THEN** the top bar has no "Read aloud" button, and `a` does nothing

#### Scenario: A PDF
- **WHEN** a PDF is open
- **THEN** there is no "Read aloud"

### Requirement: What is read and how
Chapters SHALL be read in order from the starting sentence to the end of the book, sentence by sentence. Note markers
SHALL be skipped and notes not read; pictures, empty lines, tables and program code SHALL be skipped; formulas SHALL
be read as their linear text. A heading SHALL be followed by a pause of about 700 ms, a paragraph by about 300 ms, a
line of verse by about 400 ms. A sentence longer than the voice's limit SHALL be split at punctuation, never inside a
word. Numbers and Roman numerals SHALL reach the voice in words, inflected by the words around them, by the same rules
as the Android app's: "в 1891 году" → "в тысяча восемьсот девяносто первом году", "XIX века" → "девятнадцатого века".
Sentences SHALL be synthesised ahead of the voice on a worker thread, never on the window's thread; between sentences
there MUST NOT be a silence longer than the planned pause by more than 150 ms.

#### Scenario: A note marker
- **WHEN** the sentence "Он мой compadre[14]." is read
- **THEN** "Он мой compadre" is heard, without the note's number

#### Scenario: Verse
- **WHEN** a poem of six lines is read
- **THEN** each line is a phrase of its own with a pause after it

#### Scenario: A year
- **WHEN** the voice reads "родился в 1891 году"
- **THEN** "родился в тысяча восемьсот девяносто первом году" is heard

### Requirement: The highlight and following it
The sentence being read SHALL be highlighted on the page in a calm blue-grey that differs from the search highlight and
from highlights (quotes): in Light, Sepia and Dark a blue-grey of each theme's own, in Dawn, Wave and Forest the blue of
the theme's source palette (Rosé Pine Dawn, Kanagawa, Everforest), the same colours as the Android app's. Moving the
highlight SHALL be a redraw, never a re-typesetting. When the next sentence begins on another page, the page SHALL turn
by itself with the mode's own animation (in "Scroll", the column scrolls so the sentence is in view), with no "← Back"
pill; the automatic turn MUST NOT miss more frames than a turn by key. When the reader turns or scrolls so the
highlight is out of view, following SHALL pause and the player SHALL show "Back to reading" ("К читаемому"), which
shows the highlighted sentence again and resumes following; `a` while reading does the same before it pauses.

#### Scenario: The end of a page
- **WHEN** the last sentence of page 37 has been read and the next begins on page 38
- **THEN** page 38 slides in, its first sentence is highlighted, and no "← Back" pill appears

#### Scenario: The reader went ahead
- **WHEN** during reading on page 37 the reader turns to page 40
- **THEN** the voice goes on, page 40 stays, and the player shows "Back to reading"; clicking it shows the page with the
  highlight

### Requirement: The reading position
While reading aloud, the book's position SHALL be the `Locator` of the start of the sentence being read, saved as after
a page turn (and synced like any position, `sync`). Starting again in the same book SHALL begin at that sentence.

#### Scenario: Coming back to the book
- **WHEN** the reader listened to the middle of chapter 5, closed the player and the book, and opened the book again
- **THEN** the book opens on the page with the sentence where the voice stopped

### Requirement: The player
While reading aloud is on (paused included), the foot of the page SHALL show the player in the theme's colours: pause/
play, previous and next sentence, speed, the sleep timer and close. After 4 s of reading without the pointer over it,
the player SHALL shrink to a pill in place of the page number (⏸/▶ and the speed); hovering or clicking the pill SHALL
expand it, and it SHALL stay expanded while paused. Clicks on the page SHALL turn pages and open the menu as usual.
Closing the player SHALL stop reading and remove the highlight; closing the book window SHALL stop reading. While the
voice is loading or downloading, the play button SHALL be a progress ring, not a pause button, with one line beside it
("Downloading the voice · 45 of 223 MB", "Preparing the voice…"); if the download fails, the line SHALL say so
with "Try again".

#### Scenario: Shrinking
- **WHEN** reading has gone on for 4 s with the pointer away from the player
- **THEN** the player shrinks to the pill "⏸ · 1.0×" in place of the page number

#### Scenario: Pause
- **WHEN** the reader clicks pause
- **THEN** the voice stops within 200 ms; play starts the same sentence again from its beginning

### Requirement: Keys
In a book window while reading aloud: `a` SHALL pause and resume (or first bring the highlight back, as above);
`Shift+A` SHALL close the player; `,` and `.` SHALL go to the previous and the next sentence; `<` and `>` SHALL change
the speed down and up through the presets. `Esc` SHALL close what is open over the page first (the menu, the help, a
picture) and otherwise close the player. Page keys SHALL turn pages as usual. The help card (`?`, `help`) SHALL list
these keys in a "Read aloud" section.

#### Scenario: Pausing from the keyboard
- **WHEN** the voice is reading and the highlight is on screen
- **THEN** `a` pauses it, and `a` again resumes from the start of the same sentence

### Requirement: Speed
The speed SHALL be chosen from the presets 0.8 / 1.0 / 1.2 / 1.5 / 2.0: clicking the speed button moves to the next
one. The speed SHALL be the voice's own tempo (no pitch shift), apply from the next sentence and be remembered between
starts. The default is 1.0.

#### Scenario: Faster
- **WHEN** at 1.0 the reader clicks "1.0×"
- **THEN** the button shows "1.2×", the next sentence is read faster, and after a restart the speed is still 1.2

### Requirement: The sleep timer
The timer SHALL be chosen from presets: off / 15 / 30 / 60 minutes / to the end of the chapter; clicking moves to the
next one and the button shows the minutes left. When it runs out, reading SHALL pause after the current sentence (for
"to the end of the chapter", after the chapter's last sentence). The timer SHALL reset after it fires and when the
player closes.

#### Scenario: Fifteen minutes
- **WHEN** the reader sets 15 minutes and leaves the computer
- **THEN** after 15 minutes the voice finishes its sentence and stops; the player shows play

### Requirement: Reading in the background and the system's media controls
Reading SHALL go on while the book window is not the active one, is hidden or minimised. The system's media controls
SHALL show the book and the chapter and offer play/pause and previous/next (sentence): on macOS the Now Playing
controls (Control Centre, the menu bar, the keyboard's media keys, AirPods), on Linux an MPRIS player on the session
bus (`playerctl`, media keys in Hyprland, GNOME, KDE). Reading SHALL pause when the audio device in use goes away
(headphones unplugged, Bluetooth disconnected) and SHALL NOT switch to the speakers by itself; on Linux the session
manager does this through MPRIS, and one without that rule (WirePlumber 0.5.8 of Raspberry Pi OS 13) moves the sound to
the next output. While the voice is paused
or stopped, Forzac SHALL use no CPU for it, and the voice's networks SHALL be unloaded 3 minutes after the player
closes.

#### Scenario: Media keys on Omarchy
- **WHEN** the voice is reading and the reader presses the play/pause media key
- **THEN** the voice pauses, and `playerctl metadata` names the book and the chapter

#### Scenario: Headphones
- **WHEN** the reader unplugs the headphones while the voice is reading, on macOS or on Linux with WirePlumber that
  pauses players
- **THEN** reading pauses and nothing comes out of the speakers
