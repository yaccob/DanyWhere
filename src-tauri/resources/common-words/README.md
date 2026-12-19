# Common words

These lists are an excerpt of FrequencyWords under the Creative Commons
Attribution-ShareAlike 4.0 International licence (CC BY-SA 4.0), apart
from DanyWhere's own code and its licence: files of their own, which every
package carries beside the program (`resources/common-words` in its
resource folder) and no program compiles in. The app's licence notices name
them (`licenses/config.json`, `native`), with the licence's full text.

The words of each language that
`src-tauri/crates/danywhere-core/src/known_terms_choice/context.rs` takes
for ordinary words of the collected context's pieces: such a word never
goes as a name by sound ("Vertrag" never goes for a heard "Vortrag",
"Morgen" never for "Morgan"), a name of the pieces that is nothing but such
words never goes ("Hallo", "Herr"), and a name goes without a greeting or
a title of them before it ("Cecilie", not "Hallo Cecilie"). They never
decide anything about what was heard: a name of the pieces near a heard
word goes, however common the heard word is (the user, 2026-12-19).

One file for each of 20 languages, one word per line, the most frequent
first: the 5 000 most frequent words of German (`de`) and English (`en`),
the 3 000 most frequent of Bulgarian, Catalan, Czech, Danish, French,
Hungarian, Indonesian, Italian, Dutch, Polish, Portuguese, Russian,
Slovenian, Spanish, Swedish, Turkish, Ukrainian and Vietnamese. The other
languages DanyWhere offers have no list (among them Finnish, Romanian,
Croatian, Slovak, Norwegian, Lithuanian, Latvian, Estonian and Greek):
none of their words counts as an ordinary word, and a word of theirs at a
sentence's start is held to its ending only (`another_ending`).

The app and `danywhere-server` read them at run time
(`known_terms_choice::set_common_words`, `danywhere-storage`'s
`common_words::Folder`): every `<language>.txt` here is a list, so a list
goes, or comes, as its file alone. A list that can't be read leaves its
language without one, and a folder that is missing every language, with
one line in the log that names the file or the folder. Only the tests read
the files of the source tree by name (`COMMON_WORD_LANGUAGES`,
`SourceTreeWords`), and change with them.

## Source and licence

FrequencyWords by Hermit Dave, <https://github.com/hermitdave/FrequencyWords>,
commit `525f9b560de45753a5ea01069454e72e9aa541c6`, the lists of 2018 made
from OpenSubtitles (`content/2018/<language>/<language>_50k.txt`). Their
content is licensed under the Creative Commons Attribution-ShareAlike 4.0
International licence (CC BY-SA 4.0,
<https://creativecommons.org/licenses/by-sa/4.0/>); these files are an
excerpt of them under the same licence.

## How they were made

```bash
for l in bg ca cs da de en es fr hu id it nl pl pt ru sl sv tr uk vi; do
  n=3000; case $l in de|en) n=5000;; esac
  curl -s https://raw.githubusercontent.com/hermitdave/FrequencyWords/525f9b560de45753a5ea01069454e72e9aa541c6/content/2018/$l/${l}_50k.txt \
    | cut -d' ' -f1 | grep -v '[[:digit:][:punct:]]' | grep -v '^.$' | head -$n > $l.txt
done
```

(run with a UTF-8 locale: the word itself, without its count, no word with a
digit or a sign, no word of one letter.)
