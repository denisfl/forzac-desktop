## MODIFIED Requirements

### Requirement: What the request carries
The request SHALL be a plain HTTPS `GET` of the releases URL with no cookies, no query, nothing about the books, the
reading or the settings, and no Forzac version (macOS sends the user agent `Forzac`; Linux sends `curl`'s). Nothing
else SHALL be sent anywhere, except:
- on macOS after the reader clicks "install": the appcast and the disk image it names are fetched over HTTPS from
  GitHub the same way — user agent `Forzac`, no cookies, no query, no system profile;
- when the reader starts reading aloud a book whose voice is not downloaded (`voices`): the voice's files are fetched
  over HTTPS from `voices.forzac.app` the same way, and the request says nothing about the book.

#### Scenario: The user agent on macOS
- **WHEN** the macOS app checks
- **THEN** the request's `User-Agent` is `Forzac`, without the app's or the system's version

#### Scenario: Installing sends nothing more
- **WHEN** the reader clicks "install"
- **THEN** the appcast and the disk image are requested with the user agent `Forzac` and no query, and nothing else is
  requested

#### Scenario: Downloading a voice sends nothing about the book
- **WHEN** the reader starts reading aloud a Russian book for the first time
- **THEN** only the Xenia voice's files are requested, from `voices.forzac.app`, with no query and the
  same user agent as the update check
