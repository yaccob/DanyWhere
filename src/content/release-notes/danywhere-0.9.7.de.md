## Am eigenen Server von DanyWhere anmelden

DanyWhere arbeitet jetzt auch mit einem Sharplight Server, und DanyWhere betreibt selbst einen unter `https://api.danywhere.net/v1`. Wähl auf der Seite **Server** unter **App-Einstellungen** bei **Server-Art** den **Sharplight Server**: Die Adresse steht schon da.

- **Anmelden statt einen Schlüssel einzufügen.** Wo der Server es anbietet, öffnet **Mit Google anmelden** oder **Mit GitHub anmelden** den Browser. Bist du zurück, nennt die Seite das Konto und bietet **Abmelden** an. Eine Anmeldung gilt 90 Tage, oder 30 Tage ohne Nutzung.
- **Ein neues Konto muss erst freigeschaltet werden.** Bis dahin sagt die Seite, dass der Server dieses Konto noch nicht hereinlässt. Ist es freigeschaltet, macht DanyWhere ohne neue Anmeldung weiter.
- **Was der Server tut.** Er transkribiert mit den Sprachmodellen, die er anbietet, und zeigt die Worte, während du diktierst. Ein Sprachmodell musst du trotzdem auf diesem Computer herunterladen, und die Seite sagt für jedes deiner Modelle, ob der Server oder dieser Computer es transkribiert. Kann der Server nicht, transkribiert dieser Computer, wie bei einem DanyWhere Server.
- **Was er noch nicht tut.** Ein Sharplight Server bearbeitet für DanyWhere nicht nach: Das macht weiter der im Profil eingestellte Anbieter von diesem Computer aus. Wortlisten und **Ins Englische übersetzen** gehen nur mit Whisper mit.
- **Ohne Anmeldung** geht weiterhin ein Zugangsschlüssel aus der Konsole des Servers. DanyWhere bewahrt ihn außerhalb seiner Einstellungen auf, deshalb zeigt das Feld **Zugangsschlüssel gespeichert**.

## Die Live-Vorschau spricht jede Sprache ihres Modells

Die Worte, die du beim Diktieren siehst, kommen jetzt in allen 28 Sprachen des Vorschau-Modells, nicht nur auf Deutsch und Englisch. Bei **Automatisch** läuft die Vorschau, wenn eine der Sprachen, die du sprichst, darunter ist. Kann sie nicht laufen, sagt die Zeile unter dem Schalter, warum.

Die Vorschau neben deinem Sprachmodell ist jetzt von Anfang an eingeschaltet, auf jedem Computer außer einem Intel-Mac. Ist dein Sprachmodell heruntergeladen, lädt die Einrichtung das Modell der Vorschau gleich mit.

## Modelle kommen von der eigenen Adresse von DanyWhere

Alle Sprachmodelle, die Erkennung der gesprochenen Sprache und die lokalen Modelle für die Nachbearbeitung kommen jetzt zuerst von `danywhere.net`, dann vom Spiegel von DanyWhere auf GitHub, dann von Hugging Face. Auch Netze, die Hugging Face sperren, bekommen so jedes Modell. Eine neue Installation empfiehlt **Whisper Large v3 Turbo**.

## Außerdem neu

- **Sprachaktivitätserkennung mit Earshot.** DanyWhere erkennt jetzt mit Earshot statt mit Silero, wo in einer Aufnahme gesprochen wird. Bestehende Installationen stellen einmal um; Silero bleibt auf der Seite Debug.
- **Das lokale Nachbearbeitungsmodell antwortet früher.** Sein Helfer läuft jetzt auf Sharplight 0.6.0-alpha.1667, das den vorgewärmten Anfang des Prompts wieder nutzt. Er behält die empfohlenen Sampling-Werte des Modells und braucht weniger Speicher.
- **Canary über Sharplight.** Auf einem Mac mit Apple silicon erkennt Sharplight Canary 1B v2 und Canary 180M Flash, wo **Mit Sharplight transkribieren** an ist (auf der Seite Debug; auf diesen Macs von Anfang an an).
- **Seite Nachbearbeitung.** Der Stand der Einrichtung folgt einem Anbieter, den du wählst, während die Seite offen ist. Ist ein Modell des Servers in Gebrauch, sagt die Zeile neben **Einrichten**, dass neben dem Server kein Anbieter eingerichtet ist.
