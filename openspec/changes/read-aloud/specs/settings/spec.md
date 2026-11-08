## ADDED Requirements

### Requirement: Voices
The settings SHALL have a "Voices" ("Голоса") section listing the downloaded voices, one row each: the language
with the voice's size on disk ("Russian · 223 MB"), its credit (`voices`) and "Delete" ("Удалить").
Delete SHALL ask once ("Delete the voice? It downloads again the next time you read a Russian book aloud.") and
then remove the voice's folder; a book reading aloud with that voice SHALL stop first. With no voice downloaded the
section SHALL say one line: "Voices download when you first read a book aloud." Nothing in the section SHALL start a
download.

#### Scenario: Deleting the voice
- **WHEN** the reader deletes the Russian voice and confirms
- **THEN** its folder is gone, the row disappears, and the next "Read aloud" in a Russian book downloads it again

#### Scenario: Nothing downloaded yet
- **WHEN** the reader opens the settings before ever reading aloud
- **THEN** "Voices" says "Voices download when you first read a book aloud." and offers nothing to download
