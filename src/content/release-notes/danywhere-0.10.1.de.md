## Ein markierter Text geht nur noch als Baustein mit

- **Ein Diktat schaut nicht mehr, was du markiert hast,** auf keinem System und mit keiner Einstellung. Bisher ging auf dem Mac der Text, den du beim Start markiert hattest, mit **Kontext senden** zur Nachbearbeitung mit, und eine Anweisung allein überarbeitete ihn. **Kontext senden** schickt jetzt nur noch frühere Diktate mit.
- **Um einen Text aus einer anderen App zu bearbeiten, füg ihn als Baustein hinzu:** Markiere ihn und drück **Markierten Text hinzufügen** (⌃⇧C auf dem Mac), dann sprich nur deine Anweisung. Das Modell arbeitet an deinen Bausteinen, und das Ergebnis kommt dorthin, wo der Cursor steht, wie getippter Text.
- **Bringt eine Anweisung allein nichts zurück,** sagt die Meldung jetzt, ob deine Bausteine mitgingen und die Antwort leer war oder ob es nichts zu bearbeiten gab, mit der Taste, die einen Baustein hinzufügt.
- **Einträge im Verlauf behalten die Markierung, die eine frühere Version mitschickte,** und der Zauberstab schickt sie weiter mit.

## Whisper verliert in langen Diktaten viel seltener Text

- **Mit einer Wortliste lässt Whisper in langen Diktaten nur noch selten Sätze aus.** In 0.10.0 konnte das in jedem Diktat über 30 Sekunden geschehen. In unserem Test mit 48 vorgelesenen Aufnahmen von 48 Sekunden bis 5 Minuten, auf Englisch und Deutsch, mit Whisper Small und Whisper Large v3 Turbo auf der Grafikkarte eines Macs, fehlte in 1 von 96 Texten eine Passage; mit 0.10.0 waren es 17, mit 0.9.10 waren es 4. Du kannst deine Wortlisten wieder mit Whisper benutzen.
- **In so einem Diktat hilft die Wortliste Whisper nur am Anfang,** in den ersten 15 bis 30 Sekunden. Bis 0.9.10 war es ganz ähnlich.
- **Ein Satz, den du mehrmals hintereinander sagst, bleibt im Text.** 0.10.0 konnte ihn für einen Fehler des Sprachmodells halten und Gesprochenes weglassen.

## DanyWhere fragt den Server nur noch, wenn du ihn brauchst

- **Solange niemand diktiert, fragt DanyWhere deinen Sharplight-Server nichts mehr,** auch DanyWheres eigenen nicht. Bisher fragte es beim Start und danach alle fünf Minuten; an den Aufzeichnungen des Servers ließ sich also ablesen, wann dein Computer läuft. Jetzt fragt es, wenn du diktierst oder eine Aufnahme neu transkribierst, wenn du die Seite **Server** öffnest und wenn du Adresse, Schlüssel oder Anmeldung änderst. Solange du darauf wartest, dass der Server dein Konto freischaltet, fragt DanyWhere weiter, damit es dir Bescheid sagen kann.
- **Ein Server, der nicht mehr antwortet, hält dich höchstens 5 Sekunden auf,** gezählt ab dem Beginn deines Diktats. In 0.10.0 konnte der Text eine Minute oder länger auf sich warten lassen, wenn der Server zwischen zwei Diktaten verstummte; in unserem Test waren es 60 bis 80 Sekunden. Dafür kann jetzt auch dein erstes Diktat nach dem Start von DanyWhere diese 5 Sekunden warten, weil DanyWhere es erst merkt, wenn du diktierst. Lehnt der Server die Verbindung ab, wartest du nicht.
- **Nach 30 Tagen ohne Diktat endet deine Anmeldung am Server von DanyWhere.** Die Seite **Server** sagt dann, dass sie abgelaufen ist, und du meldest dich noch einmal an. Das Diktat, das auf eine abgelaufene Anmeldung trifft, geht nicht verloren: Dein Computer transkribiert es, oder die Aufnahme wartet im **Verlauf**, wenn das Sprachmodell nicht auf deinem Computer ist.

## Außerdem neu

- **Deine Endtasten wirken auch, während ein anderes Programm die Tastatur sperrt.** Auf einem Mac kann ein Programm alle Tasten für sich behalten, wie es Browser für ein Passwort tun. Bisher beendete dann nur ein Abbruch das Diktat, und der Text war verloren. Jetzt gehen dort auch deine End- und Anweisungstasten. Die Kehrseite: Tippst du während eines Diktats ein Passwort, beendet Return oder die Leertaste darin das Diktat, wenn sie eine deiner Endtasten ist.
- **Unter Windows kann eine Taste wie die Leertaste zugleich Haltetaste und Endtaste sein.** Bisher beendete sie das Diktat dort nicht.
- **Bist du auf den Server von DanyWhere eingeladen,** sagt dir die Einrichtung jetzt, dass du sofort drin bist. Hast du dich mit einem anderen Konto angemeldet, steht unter **Fast geschafft**, dass du das eingeladene nehmen sollst.
- **Das MSI für Windows x64 ist kleiner,** rund 68 statt 86 MB. In dem von 0.10.0 lagen noch Dateien von transcribe.cpp, die DanyWhere nicht mehr benutzte.
