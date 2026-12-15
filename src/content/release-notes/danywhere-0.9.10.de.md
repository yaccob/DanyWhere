## Sharplight macht auch unter Windows und Linux deine Sprache zu Text

- **Ab Werk eingeschaltet.** Unter Windows und Linux transkribiert DanyWhere jetzt mit Sharplight, wie schon bisher auf Macs mit Apple-Chip: mit Parakeet Ultra, Canary 1B v2, Canary 180M Flash, Nemotron Streaming 3.5 und Parakeet Unified. Unter Windows auf ARM64 geht das nur mit Nemotron Streaming 3.5. transcribe.cpp, das bisher transkribiert hat, springt weiter ein, wenn Sharplight es nicht kann.
- **Deine Installation wird einmal umgestellt.** Wenn du DanyWhere unter Windows oder Linux schon benutzt, schaltet dieses Update **Mit Sharplight transkribieren** einmal ein. DanyWhere bereitet Sharplight zuerst im Hintergrund für dein Sprachmodell vor; bis das fertig ist, transkribiert transcribe.cpp wie bisher.
- **Längere Diktate können länger dauern.** In unserem Test unter Windows Anfang Dezember, nur auf dem Prozessor, brauchte Sharplight für längere Diktate mit Parakeet Ultra 8 bis 32 % länger als transcribe.cpp, mit Canary 180M Flash 16 bis 34 %. Mit einer Grafikkarte unter Windows oder Linux hat es noch niemand gemessen.
- **Der Rückweg.** Wenn du das merkst, geh zurück zu transcribe.cpp: Drück im Einstellungsfenster Strg+Umschalt+D (auf einem Mac ⌘⇧D), um die Seite **Debug** einzublenden, und schalt dort **Mit Sharplight transkribieren** aus. Hast du es einmal ausgeschaltet, bleibt es aus.
- **Zwei Modelle mehr auf Macs mit Apple-Chip.** Auch Nemotron Streaming 3.5 und Parakeet Unified laufen dort jetzt mit Sharplight. In unserem Test zeigte Nemotron die ersten Wörter nach 0,7 s Sprache statt nach 1,2 s.
- **Whisper bleibt bei transcribe.cpp,** außer du schaltest auf der Seite **Debug** den Schalter **Whisper mit Sharplight** ein. Dann bekommt Sharplight eine Aufnahme bis neun Minuten jetzt in einem Stück, und die langen Aufnahmen, denen in unseren Tests eine Passage fehlte, bleiben vollständig. Bei einer Aufnahme bis 30 Sekunden kann weiterhin eine Passage fehlen, darum bleibt der Schalter ab Werk aus.

## „Automatisch“ erkennt deine Sprache mit Sharplight

Manchen Sprachmodellen, zum Beispiel Canary, muss man sagen, welche Sprache du sprichst. Mit **Automatisch** findet DanyWhere das jetzt mit Sharplight heraus. Die Spracherkennung, die es dafür braucht (85 MB), kommt mit, wenn du das nächste Mal ein Sprachmodell herunterlädst, das sie braucht. Bis dahin funktioniert die weiter, die du schon hast.

## Macs mit Intel-Prozessor und Prozessoren ohne AVX2 diktieren über einen Server

Sharplight läuft nicht auf Macs mit Intel-Prozessor und nicht auf Prozessoren ohne AVX2. Auf so einem Computer richtet sich DanyWhere jetzt für das Diktieren über einen Server ein und bietet keine Sprachmodelle mehr zum Herunterladen an. Die Modelle, die schon dort sind, funktionieren vorerst weiter; künftige Versionen brauchen einen Server. DanyWhere sagt das nach dem Update einmal und bietet seinen eigenen Server an.

## Sprachmodelle, die DanyWhere nicht mehr ausführt

DanyWhere führt nur noch Sprachmodelle aus, die auch Sharplight laden kann: Whisper, Parakeet (TDT oder RNN-T), Canary und Qwen3-ASR, als GGUF-Dateien. Alle Modelle, die DanyWhere anbietet, gehören dazu. Whisper-Dateien im alten Format `.bin` und Modelle anderer Familien, die du selbst in den Modellordner gelegt hast, stehen nicht mehr in der Liste; die Seite **Modelle** nennt sie und löscht sie, wenn du willst. Hattest du so eines gewählt, sagt DanyWhere es dir beim Start.

## DanyWhere sagt, warum ein Diktat wartet

- **Abgemeldet oder noch nicht freigeschaltet.** Wenn deine Diktate über einen Server laufen und du abgemeldet bist, sagen das jetzt das Tray, die Fußzeile des Hauptfensters und die Meldung nach einem Diktat, mit dem Knopf **Anmelden**, statt „nicht verbunden“. Dasselbe gilt für eine abgelaufene Anmeldung und für ein Konto, das der Server noch nicht freigeschaltet hat.
- **Auch im Verlauf.** Ein Diktat, das keinen Text bekommen hat, sagt, was zu tun ist, bevor du es neu transkribierst.

## Weitertippen, während DanyWhere noch schreibt (macOS, ab Werk aus)

Mit **Getipptes nachschicken** auf der Seite **Bedienungshilfen** der App-Einstellungen kommen die Tasten, die du drückst, während ein Diktat aufgenommen und verarbeitet wird, nach seinem Text in der App an, in der Reihenfolge, in der du sie getippt hast. DanyWheres eigene Tastenkombinationen, ein Mausklick und ein Fensterwechsel wirken weiter sofort; was du vor dem Wechsel getippt hast, geht in das Fenster, das du verlässt. Es braucht die Bedienungshilfen, und unter Windows und Linux gibt es das noch nicht.

## Außerdem neu

- **Hardwarebeschleunigung** auf der Seite **Debug** bietet nur noch **Automatisch** und **CPU** an. Hattest du dort eine bestimmte Grafikkarte gewählt, gilt jetzt **Automatisch**.
- **Weniger Anfragen an deinen Server.** DanyWhere fragt einen Sharplight-Server alle 5 Minuten nach seinen Modellen statt alle 15 Sekunden, und vor einem Diktat, wenn seine Liste älter als 30 Sekunden ist.
