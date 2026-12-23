## MODIFIED Requirements

### Requirement: The book's menu
A "⋯" button SHALL appear next to a book's title under the pointer and on the selected book; a click on it, or a
right click on the book, SHALL open a menu with "About the book", "Edit…" (`Editing a book's details`), "Add to shelf"
(`Shelves`), "Highlights and bookmarks" ("Цитаты и закладки"), "Mark as finished" ("Отметить прочитанной"), "Read
again" ("Читать заново"), "Send to Kindle" (`send-to-kindle`) and "Remove from library". `Delete` and `d` SHALL still ask to remove
the selected book.

"Highlights and bookmarks" SHALL open the book where it was left with the contents panel on its "Highlights" tab, this
time only; a PDF, which has neither, SHALL NOT have the item. "Mark as finished" SHALL show for a book that is not
finished: the book then reads as finished in the library, leaves "Continue reading" and is in the reading log as
finished now (`reading-log`, once in 30 days); its place SHALL stay, and opening it counts the share by the place again.
"Read again" SHALL show for a book opened at least once: its place becomes its start and it opens there; its bookmarks,
highlights, reading log and finishes SHALL stay. In a window that has the book open already it goes to the start as a
jump, with the way back.

#### Scenario: Removing from the menu
- **WHEN** the reader clicks "⋯" under a book and chooses "Remove from library"
- **THEN** the library asks "Remove “title” from the library?" as `Removing a book` says

#### Scenario: Finished elsewhere
- **WHEN** the reader chooses "Mark as finished" for a book read to 40 %
- **THEN** it shows "Finished", the "Continue reading" card has another book, the stats count it this month, and opening
  it shows the page it was left on

#### Scenario: Reading again
- **WHEN** the reader chooses "Read again" for a finished book with two highlights
- **THEN** it opens on its first page, both highlights are there and the stats still count it as finished
