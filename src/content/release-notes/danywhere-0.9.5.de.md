## Live-Vorschau mit jedem Sprachmodell

**Live-Vorschau mit jedem Sprachmodell** zeigt deine Worte im Overlay **Live** schon beim Sprechen, egal welches Sprachmodell du gewählt hast: Nemotron Streaming 3.5 hört nur für die Vorschau mit, und der eingefügte Text kommt weiter von deinem eigenen Modell. Sie funktioniert für Diktate auf Deutsch und Englisch auf Macs mit Apple Silicon und bleibt aus, bis du sie unter **Erweitert** einschaltest. Sie braucht Nemotron Streaming 3.5: Solange das Modell fehlt, bietet die Zeile des Schalters **Herunterladen (716 MB)** an, und dein eigenes Sprachmodell bleibt gewählt.

## Parakeet Ultra läuft auf Macs mit Apple Silicon über Sharplight

Auf einem Mac mit Apple Silicon macht DanyWhere jetzt mit Sharplight statt mit transcribe.cpp aus deinen Aufnahmen Text, wenn dein Sprachmodell **Parakeet Ultra** ist. Jedes andere Sprachmodell, Intel-Macs, Windows und Linux bleiben bei transcribe.cpp.

- **Nach dem Update.** Etwa 15 Sekunden nach dem Start bereitet DanyWhere Parakeet Ultra einmal im Hintergrund vor, nie während einer Aufnahme. Bis dahin transkribiert transcribe.cpp wie bisher.
- **Womit du rechnen kannst.** Gemessen auf einem M1 Pro war der Text eines Zwei-Minuten-Diktats 0,9 Sekunden nach der Endtaste da statt nach 3,7 Sekunden, und es fehlte kein Wort. Parakeet Ultra braucht so mehr Arbeitsspeicher: etwa 0,9 GB statt 0,2 GB.
- **Wenn Sharplight es nicht kann.** Dann transkribiert transcribe.cpp dieselbe Aufnahme: Der Text kommt später, und nichts geht verloren.
- **Der Rückweg.** Drück im Einstellungsfenster ⌘⇧D, um die Seite **Debug** einzublenden, und schalt dort **Mit Sharplight transkribieren** aus.

## Außerdem neu

- **Linux: Das Overlay zeigt sich ab Werk, wo es kann.** Eine neue Installation beginnt mit **Overlay** auf **Live**, wenn DanyWhere beim Start eine Layer Shell findet, und sonst auf **Keine**. Eine bestehende Installation behält ihre Einstellung. Wo das Overlay ein gewöhnliches Fenster ist, sagt es seine Zeile jetzt.
- **Tastenzeilen zeigen, was nachbearbeitet wird.** Die Zeile einer Halte- oder Endtaste trägt die Marke **Nachbearbeiten**, wenn ein Diktat, das so endet, ohne Anweisungstaste nachbearbeitet wird. Steht die **Nachbearbeitung** auf **Nie**, ist **Kontext** ausgegraut und sagt, warum.
- **Gratis nachbearbeiten ohne ERNIE 5.5 Flash.** OpenRouter bietet es nicht mehr gratis an. Der Gratis-Weg probiert jetzt zuerst Particle 1, dann Nemotron 3.5 Super.
- **Linux: Einfüge-Werkzeuge werden ohne `which` gefunden.** Auf einem System ohne den Befehl `which` hielt DanyWhere `wtype`, `wl-copy` und seine anderen Werkzeuge für fehlend, obwohl sie installiert waren.
- **Tastenkombinationen ab dem Start.** DanyWhere meldet deine Tastenkombinationen beim Start jetzt selbst an, ohne auf die Seite seines Fensters zu warten.
