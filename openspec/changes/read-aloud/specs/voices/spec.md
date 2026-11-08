## ADDED Requirements

### Requirement: One voice per language
Each language SHALL have at most one voice, chosen for that language by listening (the maintainer's rule: a model made
for the language, not a multilingual one); there SHALL be no voice picker. The list of voices SHALL be built into the
app — language, the voice's name, its files with their sizes and SHA-256, its credit and licence — and SHALL change only
with an app version; Forzac SHALL NOT fetch a catalogue. With this change the list has one voice: Russian (`ru`) —
"Xenia" ("Ксения"), Silero `v5_6_ru`, speaker `xenia`, 24 kHz, the files the Android app's `voice_ru` pack ships.

#### Scenario: A Russian book
- **WHEN** the reader starts reading aloud a book in Russian
- **THEN** the voice is Xenia

### Requirement: Downloading a voice on first use
A voice SHALL NOT be part of the app. The first time the reader starts reading aloud a book in a language whose voice is
not on the computer, Forzac SHALL download the voice's files over HTTPS from `voices.forzac.app`, in the background,
showing the progress in the player. The download SHALL go into a temporary folder beside the voices' folder, every file
SHALL be checked against its SHA-256 from the built-in list, and only then SHALL the voice be moved into place and
reading begin. A file that does not match SHALL be deleted and the player SHALL say the voice did not download, with
"Try again". Closing the player SHALL cancel the download and delete its partial files. At most one voice SHALL download
at a time per process; a second book window waiting for the same voice SHALL show the same progress.

#### Scenario: The first Russian book
- **WHEN** the reader presses `a` in a Russian book for the first time
- **THEN** the player shows "Downloading the voice · 0 of 223 MB", the count grows, and when the files are checked
  the voice reads the first sentence

#### Scenario: No connection
- **WHEN** the computer is offline and the reader starts reading aloud a Russian book for the first time
- **THEN** the player says "The voice didn't download." with "Try again", and nothing is left in the voices' folder

#### Scenario: A damaged file
- **WHEN** a downloaded file's SHA-256 does not match the built-in list
- **THEN** the file is deleted, the voice is not installed, and the player offers "Try again"

### Requirement: Where voices live
Voices SHALL be kept in `$XDG_DATA_HOME/forzac/voices/<language>-<voice>/` on Linux (`~/.local/share/…` by default)
and in `~/Library/Application Support/Forzac/voices/<language>-<voice>/` on macOS — beside the reading state, never in
the Books folder, so they are neither synced nor shown in the library. A voice folder with files missing or not matching
the list SHALL count as not downloaded.

#### Scenario: A synced Books folder
- **WHEN** the Books folder is in Dropbox and the Xenia voice is downloaded
- **THEN** nothing of the voice is in the Books folder

### Requirement: Credits and licences
Each voice SHALL name its authors with a link, as its licence and its authors' permission require: "Xenia voice by
Silero" → silero.ai. The credit SHALL show in Settings › Voices and in About. The credit is the only place in the
interface that names the voice. The voice's and the runtime's licences SHALL be among the app's licences
(`share/licenses/forzac`, the macOS app's `Contents/Resources/licenses`). A voice SHALL be published on
`voices.forzac.app` only under a licence (or its authors' permission) that allows it for the app as it is distributed —
for Xenia, CC BY-NC-SA 4.0 in a free app — with a note beside the files naming the licence, the changes made to the
files and any limits on their use.

#### Scenario: Who made the voice
- **WHEN** the reader opens Settings › Voices with Xenia downloaded
- **THEN** the row says "Xenia voice by Silero", and "Silero" opens silero.ai
