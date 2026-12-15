## Macs mit Intel-Prozessor brauchen jetzt einen Server

**Auf einem Mac mit Intel-Prozessor und auf einem Prozessor ohne AVX2 laufen keine Sprachmodelle mehr.** Das gilt auch für die Modelle, die schon auf so einem Computer sind: Ab diesem Update transkribieren sie nicht mehr, und du kannst sie auf der Seite **Modelle** löschen. Um dort weiter zu diktieren, verbinde DanyWhere auf der Seite **Server** der App-Einstellungen mit einem Server: mit DanyWheres eigenem, der dein Konto nach der Anmeldung erst freischalten muss, oder mit einem, den du oder deine Firma betreibt.

## Alle Sprachmodelle auf deinem Computer laufen mit Sharplight

- **transcribe.cpp ist weg,** das bisher eingesprungen ist, wenn Sharplight nicht konnte. Alle Sprachmodelle auf deinem Computer laufen jetzt mit Sharplight, auch Whisper, und die Pakete sind kleiner: Das Debian-Paket für x64 zum Beispiel hat 87 MB statt 108 MB.
- **Wenn du Sharplight ausgeschaltet hattest,** laufen deine Diktate ab jetzt trotzdem damit. Die Schalter **Mit Sharplight transkribieren** und **Whisper mit Sharplight** auf der Seite **Debug** gibt es nicht mehr, und damit auch keinen Rückweg zu transcribe.cpp.
- **Whisper lässt deinen Text ganz.** Whisper ist bisher bei transcribe.cpp geblieben, weil ihm mit Sharplight Passagen fehlten. In unserem Test mit 1383 kurzen Aufnahmen in 18 Sprachen schreibt Whisper Large v3 Turbo jetzt in 1373 davon dieselben Wörter wie mit transcribe.cpp, und in 2 fehlt eine Passage, vorher in 145. Es braucht mehr Arbeitsspeicher als mit transcribe.cpp: auf dem Prozessor bis zu 1,4 GB statt 1 GB.
- **Windows auf ARM64 rechnet jedes Modell mit Sharplight.** Bisher ging das nur mit Nemotron Streaming 3.5. Alle sechs Modelle, die wir dort gemessen haben, waren schneller als mit transcribe.cpp; Parakeet Ultra zum Beispiel brauchte für zwei Minuten Sprache 11 s statt 22 s.

## Dein Text ist schneller da

- **Über einen Sharplight-Server,** auch über DanyWheres eigenen, wird das letzte Stück deines Diktats schon hochgeladen, während du noch sprichst, solange die Live-Vorschau über denselben Server läuft. In unserem Test war der Text eines Diktats von 28 Sekunden 0,2 s nach dem Stopp da statt nach 0,4 s, über eine langsame Verbindung nach 0,2 s statt nach 1,7 s.
- **Die Grafikkarte lässt dich nicht warten.** Nach einem Download und nach manchen Updates muss DanyWhere ein Sprachmodell für deine Grafikkarte vorbereiten. Bis das fertig ist, transkribiert der Prozessor; das dauert länger, und die Seite **Modelle** sagt es. Die Vorbereitung beginnt gleich nach dem Download mit dem Modell, mit dem du diktierst, und pausiert, während du diktierst.
- **Sprachmodelle passen öfter auf die Grafikkarte.** Unter Windows und Linux lässt DanyWhere vom eigenen Speicher einer Grafikkarte jetzt 512 MB frei statt 1 GB. Passt ein Modell trotzdem nicht darauf, rechnet der Prozessor.
- **Wenn ein Sprachmodell hängt,** merkt DanyWhere es viel früher und versucht das Diktat von selbst noch einmal, wenn nötig auf dem Prozessor. In unserem Test mit 21 Sekunden Sprache kam der Text nach 22 s statt nach 214 s.

## Lange Aufnahmen und eigene Modelldateien

- **Lange Aufnahmen ohne Zerlegen.** Ist **Lange Aufnahmen aufteilen** ausgeschaltet, läuft jetzt auch eine Aufnahme von mehr als neun Minuten mit Sharplight, nur an Sprechpausen in Stücke von höchstens neun Minuten geteilt. Auf einer fast vollen Grafikkarte konnte so ein Diktat mit Parakeet Unified in 0.9.10 ganz ohne Text enden; das passiert nicht mehr.
- **Auch deine eigenen Modelldateien laufen mit Sharplight:** Whisper, Parakeet, Canary und Qwen3-ASR als GGUF-Dateien, und neu auch NVIDIAs eigene Nemotron-Dateien. Kann Sharplight eine Datei nicht lesen, sagt es die Seite **Modelle**.
- **Manche davon brauchen ohne Grafikkarte länger.** Auf einem x64-Prozessor braucht Qwen3-ASR fünf- bis sechsmal so lange wie mit transcribe.cpp, und eigene Parakeet- und Canary-Dateien brauchen für zwei Minuten Sprache meist 20 bis 60 % länger.

## Außerdem neu

- **Ohne Grafikkarte ist Parakeet Ultra empfohlen.** Auf so einem Computer empfehlen die Einrichtung und die Seite **Modelle** jetzt Parakeet Ultra, wenn es alle deine Sprachen kennt, weil Whisper Large v3 Turbo dort sehr langsam ist. Modelle, die du schon benutzt, bleiben, wie sie sind.
- **Ein Diktat ohne Text sagt, was hilft:** zu wenig freier Arbeitsspeicher, ein beschädigtes Sprachmodell oder ein fehlender Teil von DanyWhere. Die Aufnahme bleibt im **Verlauf**, dort kannst du sie neu transkribieren.
- **„Automatisch“ erkennt deine Sprache nur noch mit Sharplight.** Die Spracherkennung, die es dafür braucht (85 MB), kommt jetzt von selbst, wo ein Sprachmodell sie braucht, und die alte wird gelöscht.
- **Nicht mehr auf der Seite Debug:** die Wahl des **VAD-Backends**. DanyWhere erkennt Sprechpausen mit Earshot, wie schon bisher ab Werk. Auf der Befehlszeile gibt es `--engine` und `--device-index` nicht mehr.
