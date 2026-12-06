## Der Verlauf zeigt bei jedem Diktat dieselben Angaben

Jeder Eintrag im Verlauf hat jetzt dieselben Angaben an denselben Stellen: seine Fassungen, wie er nachbearbeitet wurde, eine gesprochene Anweisung und was gesendet wurde.

- **Zeigen, was gesendet wurde** zeigt jede Anfrage wörtlich, mit DanyWheres festem Rahmen und allen Tags, die Kontext, Markierung und Diktat kennzeichnen, für jeden neuen Schritt der Nachbearbeitung.
- **Zu jedem neuen Diktat behält der Verlauf** das Profil, die Tastenkombination, die es beendet hat, warum eine gewünschte Nachbearbeitung gescheitert ist, und den Text genau so, wie er in die App ging; **Zeigen, was gesendet wurde** zeigt diesen Text auch, wenn nichts an einen Anbieter ging.
- **✨ mit eigener Anweisung** geht auch, wenn kein Prompt aktiv ist: Die Anweisung läuft dann allein, und ihr Ergebnis kommt als neue Fassung dazu.
- Beim Löschen eines Eintrags, dessen Text als Kontext hinausging, sagt DanyWhere, dass der Text in den späteren Anfragen bleibt, die ihn mitgeschickt haben.

## Server im eigenen Netz, direkt erreicht

Server für die Nachbearbeitung im eigenen Netz, etwa Ollama auf einem anderen Computer zu Hause oder einer, den du über Tailscale erreichst, erreicht DanyWhere jetzt direkt statt über einen Proxy; auf dem Mac ebenso die Hosts, die deine Proxy-Einstellungen vom Proxy ausnehmen.

## Außerdem neu

- **Lange Diktate mit dem Modell auf diesem Computer:** Seine Antwort darf jetzt mit der Aufnahme wachsen, statt nach etwa 10 Minuten Sprache abzubrechen, und ein Diktat, das für das Modell zu lang ist, bekommt einen Hinweis, der das sagt.
- **Einfügen auf einem ausgelasteten Computer:** Auf macOS und Windows gibt DanyWhere einer App, die ein eingefügtes Diktat langsam abholt, jetzt eine ganze Sekunde, bevor es zurücklegt, was du kopiert hattest. So fügt ein ausgelasteter Computer nicht mehr deine alte Zwischenablage statt des Diktats ein. Unter Windows bleibt außerdem ein Passwort, das ein Passwortmanager kopiert hat, nach einem Diktat aus dem Verlauf der Zwischenablage (Win+V) heraus.
- **Nichts Erkanntes geht verloren**, wenn DanyWhere beendet wird, abstürzt oder für ein Update neu startet, während ein Diktat nachbearbeitet wird: Der nächste Start legt seinen Text in den Verlauf.
- Ein Abbruch genau in dem Moment, in dem die nächste Aufnahme startet, lässt das Mikrofon nicht mehr an und die Endtasten nicht mehr belegt.
- Ein Feld für eine Tastenkombination behält nach Escape den Tastaturfokus.
- DanyWhere startet doppelt so schnell, wenn ein anderes Programm seinen Verlauf festhält.
- Auf Arabisch und Hebräisch spiegelt sich das Overlay der Aufnahme richtig, und Tastenkombinationen wie ⌘V stehen von links nach rechts; in allen Sprachen läuft das Häkchen der Anweisung nicht mehr in den Abbrechen-Knopf.
- Unter der Haube wechselt DanyWhere auf Tauri 2.12 und einen neueren Updater, der sechs Sicherheitsmeldungen zum Entpacken von Updates unter Windows schließt, und das Log nennt den genauen Bau.
