## Über den eigenen Server von DanyWhere diktieren

DanyWhere betreibt einen eigenen Sharplight Server unter `https://api.danywhere.net/v1`. Er macht aus deiner Sprache Text und zeigt die Worte schon beim Sprechen, so dass du diktieren kannst, ohne ein Sprachmodell herunterzuladen, auch auf einem Computer, der für eines zu langsam ist. Du meldest dich mit Google an, und Tester schalten wir von Hand frei.

- **In der Einrichtung.** Ein neuer Schritt nach deinen Sprachen fragt **Wo soll deine Sprache zu Text werden?** **Auf dem Server von DanyWhere** braucht keinen Download: Deine Aufnahmen gehen an den Server, der den Text zurückschickt. **Auf diesem Computer** lädt ein Sprachmodell herunter, und deine Aufnahmen bleiben hier. **Empfohlen für diesen Computer** steht beim Server, wenn dieser Computer keine GPU hat oder das eigene Nachbearbeitungsmodell von DanyWhere nicht ausführen kann. Schreibt der Server eine deiner Sprachen noch nicht, sagt es seine Karte.
- **Mit Google anmelden.** Dein Browser öffnet die Seite von Google; wenn dort „Fertig“ steht, komm zurück. Dein Google-Passwort sieht DanyWhere nie. Eine Anmeldung gilt 90 Tage, oder 30 Tage ohne Nutzung.
- **Bis wir dich freischalten,** bittet dich **Fast geschafft**, dich einmal auf account.danywhere.net mit demselben Google-Konto anzumelden. **Inzwischen weitermachen** schließt die Einrichtung ab, wo **Probier es aus!** dann **Warten auf Freischaltung** sagt, und **Stattdessen diesen Computer nutzen** lädt doch ein Sprachmodell herunter. Bist du freigeschaltet, sagt die Einrichtung **Du bist drin**; nach der Einrichtung sagt dir eine Mitteilung deines Systems: **Du kannst jetzt diktieren. Der Server von DanyWhere hat dich freigeschaltet.**
- **Nach einem Update** wählst du auf der Seite **Server** unter **App-Einstellungen** bei **Server-Art** den **Sharplight Server**: Die Adresse steht schon da. Wo der Server es anbietet, öffnet **Mit Google anmelden** oder **Mit GitHub anmelden** den Browser, und die Seite nennt danach das Konto und bietet **Abmelden** an. Ohne Anmeldung geht weiterhin ein Zugangsschlüssel aus der Konsole des Servers; DanyWhere bewahrt ihn außerhalb seiner Einstellungen auf, deshalb zeigt das Feld **Zugangsschlüssel gespeichert**.
- **Ohne Sprachmodell auf diesem Computer** transkribiert der Server jedes Diktat. Kann er eines nicht annehmen, bevor du freigeschaltet bist oder wenn er nicht erreichbar ist, kommt die Aufnahme trotzdem in den **Verlauf**, und der Hinweis **Server zum Diktieren nötig** sagt, warum: Transkribier sie dort noch einmal, sobald der Server funktioniert. Mit einem eigenen Sprachmodell transkribiert dieser Computer, wann immer der Server nicht kann, wie bisher.
- **Live-Worte früher.** Über den Server erscheint das erste Wort der Live-Vorschau jetzt nach etwa 0,7 s statt nach etwa 2 s.

## Der Server wählt ein Sprachmodell je Sprache und verbessert deine Texte

- **Ein Sprachmodell für deine Sprachen.** Der Server sagt in einer kleinen Datei neben seiner API, welches seiner Sprachmodelle welche Sprache schreibt, so dass sich das ohne ein Update von DanyWhere ändern kann. Auf dem Server von DanyWhere schreibt Qwen3-ASR Japanisch. Solange du kein Modell hast, das laufen kann, wählt DanyWhere selbst das Modell des Servers für deine Sprachen; unter **Diktieren mit** auf der Seite **Server** wählst du ein anderes Modell des Servers, und **Modelle** zeigt es als **Auf dem Server**.
- **Nachbearbeitung auf dem Server.** Sobald dich der Server hineinlässt, verbessert er auch deine Texte, ab Werk mit Gemma 4 26B: Auf dem Weg über den Server fragt **Texte verbessern lassen** nichts und zeigt **Auf dem Server: Gemma 4 26B**. **Nachbearbeitet von**, unter **Nachbearbeitung auf dem Server** auf der Seite **Server**, wählt ein anderes seiner Modelle oder diesen Computer, und DanyWhere behält deine Wahl, solange der Server sie anbietet. Welche Diktate nachbearbeitet werden, legst du weiter unter **Grundeinstellungen › Nachbearbeitung › Wann** fest.
- **Was noch nicht über den Server geht.** Wortlisten und **Ins Englische übersetzen** gehen nur mit Whisper mit. Ein Sharplight Server reicht nichts an deinen Anbieter weiter, deshalb gibt es **Im Profil eingestellter Anbieter, über den Server** dort nicht.

## Die Live-Vorschau spricht jede Sprache ihres Modells

Die Worte, die du beim Diktieren siehst, kommen jetzt in allen 28 Sprachen des Vorschau-Modells, nicht nur auf Deutsch und Englisch. Bei **Automatisch** läuft die Vorschau, wenn eine der Sprachen, die du sprichst, darunter ist. Kann sie nicht laufen, sagt die Zeile unter dem Schalter, warum.

Die Vorschau neben deinem Sprachmodell ist jetzt von Anfang an eingeschaltet, auf jedem Computer außer einem Intel-Mac. Ist dein Sprachmodell heruntergeladen, lädt die Einrichtung das Modell der Vorschau gleich mit.

## Modelle kommen von der eigenen Adresse von DanyWhere

Alle Sprachmodelle, die Erkennung der gesprochenen Sprache und die lokalen Modelle für die Nachbearbeitung kommen jetzt zuerst von `danywhere.net`, dann vom Spiegel von DanyWhere auf GitHub, dann von Hugging Face. Auch Netze, die Hugging Face sperren, bekommen so jedes Modell. Eine neue Installation, die auf diesem Computer transkribiert, empfiehlt **Whisper Large v3 Turbo**.

## Außerdem neu

- **Sharplight 0.6.0-alpha.1706 in beiden Helfern,** dem für die Live-Vorschau und die Spracherkennung durch Sharplight und dem für das lokale Nachbearbeitungsmodell. Auf NVIDIAs GB10 (wie in einem DGX Spark) kostet Vulkan eine neue Eingabelänge keine Sekunden mehr, und Whisper über Sharplight ist, wo es eingeschaltet ist, auf einem M1 Pro 7 bis 9 % schneller.
- **Das lokale Nachbearbeitungsmodell antwortet früher.** Sein Helfer nutzt den vorgewärmten Anfang des Prompts wieder, behält die empfohlenen Sampling-Werte des Modells und braucht weniger Speicher.
- **Sprachaktivitätserkennung mit Earshot.** DanyWhere erkennt jetzt mit Earshot statt mit Silero, wo in einer Aufnahme gesprochen wird. Bestehende Installationen stellen einmal um; Silero bleibt auf der Seite Debug.
- **Canary über Sharplight.** Auf einem Mac mit Apple silicon erkennt Sharplight Canary 1B v2 und Canary 180M Flash, wo **Mit Sharplight transkribieren** an ist (auf der Seite Debug; auf diesen Macs von Anfang an an).
- **Seite Nachbearbeitung.** Der Stand der Einrichtung folgt einem Anbieter, den du wählst, während die Seite offen ist. Ist ein Modell des Servers in Gebrauch, sagt die Zeile neben **Einrichten**, dass neben dem Server kein Anbieter eingerichtet ist.
