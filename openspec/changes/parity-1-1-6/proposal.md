## Why

Since the recheck of 2026-11-05 Android went from 1.0.4 to 1.1.6 and iOS caught up with it. Three of its changes are about reading on any device, and the desktop lacks them: a finished book cannot be marked or started again from the library, the "← Back" pill shows after a jump to the next page, and in "Scroll" the bookmark ribbon hangs at the window's top, away from the line it marks.

## What Changes

- The book's menu in the library gets "Highlights and bookmarks", "Mark as finished" and "Read again".
- A jump to the same or the neighbouring page is not remembered and shows no pill, in books and PDFs.
- In "Scroll" the ribbon hangs from a slot at the marked line, moves with the text, and a click on it removes the bookmark.

Not in this change: Android's "Share book" (the file is in the Books folder), and its slider ignoring a tap on the track — a finger's accident that a mouse does not have.

No setting is added.

## Capabilities

### New Capabilities
<!-- none -->

### Modified Capabilities
- `library`: the book's menu.
- `reader-navigation`: which jumps are remembered.
- `pdf-reading`: the same for pages.
- `bookmarks`: the ribbon in "Scroll" and the click on it.

## Impact

Core: `state` (`mark_finished`, `restart`), `log` (`finish_book`), `BookPages::near`, `ChapterLayout::near`, `PageStyle::slot_ribbon_width`, their C ABI. Both shells: the library's menu, `go_to`, the ribbon in "Scroll". The state file's format does not change.
