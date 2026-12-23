## 1. Core

- [x] 1.1 `Store::mark_finished`, `Store::restart`, `log::finish_book` — check: `a_book_is_marked_finished_and_read_again`
- [x] 1.2 `BookPages::near`, `ChapterLayout::near` — check: `book_pages_are_the_chapters_pages`
- [x] 1.3 `PageStyle::slot_ribbon_width`, the C ABI, the strings in English and Russian

## 2. Shells (GTK and macOS)

- [x] 2.1 The three items of the book's menu; a window of the book open already goes to its start or shows the highlights
- [x] 2.2 No pill and nothing remembered for a jump to the same or the neighbouring page, in books and PDFs
- [x] 2.3 The ribbon in "Scroll": from a slot at the line, its slide, the click on it
- [x] 2.4 macOS "Scroll": only the chapters down to the window's bottom are measured in a frame. Every frame typeset the book to its end: on an M2 Max at 120 Hz, a 30-chapter book, 25 screens, the median frame 30.8 ms before and 8.3 ms after
- [x] 2.5 macOS "Scroll": the core keeps the layouts around the chapter asked for, not around the one the column was opened at. From the fifth chapter on, the chapter on screen was typeset again in every frame (7–8 ms each) — check: `scrolling_far_from_the_paginated_chapter_keeps_the_chapters_on_screen`; on a calm M2 Max, three runs of 25 screens each: 23 of 1068 frames missed before, 13 of 1072 after, most of them as the movement ends and the next screens are drawn. (0 of 506, first written here, was measured while a build kept the processor at full speed; and `--turns` counted 50 ms after "Scroll" had stopped, corrected)

## 3. Check

- [x] 3.1 `cargo fmt`, `clippy` and tests of the core; `clippy` and a build of the GTK shell on Fedora; `macos/build.sh`; `openspec validate parity-1-1-6 --strict`
- [x] 3.2 On the Mac and, in a container, on Linux: each menu item in a throwaway home, the state file and the log after it; the pill after near and far jumps; the ribbon in windows 700 and 420 px wide, on a dark theme (Mac), a click on it (Mac; on Linux `click_ribbon` ran on a book marked at every paragraph, not seen by itself)
- [x] 3.3 On the Mac: no CPU in 6 s with a ribbon on screen
- [x] 3.4 On the Mac, a 20-page PDF: no pill after a jump to the neighbouring page, the pill after a far one and one turn later, gone after two turns
- [ ] 3.5 By hand: the slide in motion, and scrolling with ribbons on the Pi 5 — the Mac checked by the maintainer on 2026-12-23; the Pi 5 not yet
