## MODIFIED Requirements

### Requirement: Menu and contents
The menu SHALL have the title, a slider by page and "Page N of M". "Aa" MUST NOT offer text settings on a PDF. The contents SHALL list the PDF's outline, or say it has none. The "Bookmarks" and "Highlights" tabs MUST NOT show on a PDF. A jump to the neighbouring page (in a spread, the neighbouring pair) SHALL NOT show the "← Back" pill.

#### Scenario: Slider
- **WHEN** the reader drags the slider to page 120 and releases
- **THEN** page 120 shows with the "← Back" pill

#### Scenario: The next page
- **WHEN** the reader on page 119 goes to page 120 with the slider, the contents or a link
- **THEN** page 120 shows without the pill
