## Ein DanyWhere Server kann für dich transkribieren

Ein DanyWhere Server transkribiert statt dieses Computers und zeigt die Worte, während du diktierst, mit den Sprachmodellen, die er anbietet. Du trägst ihn auf der neuen Seite **Server** unter **App-Einstellungen** ein. Du brauchst Adresse und Zugangsschlüssel von jemandem, der einen DanyWhere Server betreibt.

- **Server verwenden.** Trag **Adresse** und **Zugangsschlüssel** ein. Die Seite sagt dann **Verbunden mit …**, was der Server anbietet und für jedes Sprachmodell, das du gewählt hast, ob der Server oder dieser Computer transkribiert. Ist der Schalter aus, transkribiert dieser Computer, und Adresse und Zugangsschlüssel bleiben gespeichert.
- **Wenn der Server es nicht kann.** Antwortet er nicht oder schafft er eine Aufnahme nicht, transkribiert dieser Computer dieselbe Aufnahme wie bisher. Der Hinweis **Server hat nicht transkribiert** sagt es und führt mit **Server-Einstellungen öffnen** zur Seite. Ein Sprachmodell, das der Server nicht anbietet, transkribiert dieser Computer.
- **Im Tray.** Das Menü von DanyWhere hat eine Zeile, die sagt, wer transkribiert, etwa **Server … transkribiert** oder **⚠ Server nicht verbunden: Dieser Computer transkribiert**. Ein Klick darauf öffnet die Seite.
- **Noch nicht über den Server.** Wortlisten und **Ins Englische übersetzen** gehen nicht mit. Und Whisper Large v3 Turbo kann dort aus einem langen Diktat eine Passage auslassen: In einer Aufnahme von zwei Minuten fehlten 42 von 339 Wörtern. Nimm für lange Diktate ein anderes Sprachmodell.
- **Verschlüsselung.** Eine Adresse, die mit `ws://` beginnt, ist nicht verschlüsselt: Ton und Zugangsschlüssel gehen offen über das Netz. Nimm `wss://` oder ein VPN; die Seite warnt dich, wo es darauf ankommt.

## Auch die Nachbearbeitung kann auf dem Server laufen

**Nachbearbeitung auf dem Server**, auf derselben Seite, entscheidet, wer ein Diktat nachbearbeitet, wenn ein DanyWhere Server verwendet wird. Die Seite sagt auch, was der Server anbietet. **Nachbearbeitet von** hat bis zu drei Möglichkeiten:

- **Im Profil eingestellter Anbieter, von diesem Computer.** Wie bisher, und das gilt, bis du etwas anderes wählst.
- **Ein Modell auf dem Server.** Das Diktat geht an den Server; kein anderer Anbieter bekommt es. Wird ein Diktat nachbearbeitet, macht das der Server mit diesem Modell, in jedem Profil, und die Nachbearbeitung gilt als eingerichtet, auch ohne eigenen Anbieter.
- **Im Profil eingestellter Anbieter, über den Server.** Das Diktat und der API-Schlüssel des Profils gehen an den Server, der den Anbieter fragt.

**Wenn der Server nicht nachbearbeitet** legt fest, was dann geschieht: **Text einfügen, wie er diktiert wurde**, oder **Im Profil eingestellten Anbieter verwenden, mit Warnung**. In beiden Fällen sagt es dir ein Hinweis.

## Der Verlauf sagt, wo ein Diktat gerechnet wurde

Ein Diktat, das mit einem Server entstand, sagt im **Verlauf** jetzt, wo sein Text gerechnet wurde. Ein Zeichen nach der Uhrzeit des Eintrags zeigt es, eine Wolke für den Server und ein Laptop für diesen Computer, und sagt den Satz, wenn du mit der Maus darauf zeigst: **Transkribiert mit Parakeet Ultra auf dem Server …**, oder **… auf diesem Computer, weil der Server nicht antwortete**, es nicht konnte oder das Modell nicht anbietet. Die Zeile unter einer nachbearbeiteten Fassung sagt dasselbe über die Nachbearbeitung.

Was diesen Computer verlassen hat, nennt den Server ebenfalls: Der aufgeklappte Eintrag führt auf, was gesendet wurde, etwa **Gesendet an den DanyWhere Server …: Aufnahme**. Hat ein Anbieter über den Server nachbearbeitet, nennt der Eintrag beide und sagt, dass der API-Schlüssel des Profils mit an den Server ging.

## Kontext aus einem Fenster oder aus der ganzen App

- **Frühere Diktate aus.** Unter **Grundeinstellungen › Nachbearbeitung › Kontext aus früheren Diktaten** wählst du, ob frühere Diktate aus **demselben Fenster** als Kontext mitgehen, wie bisher, oder aus **derselben App**, egal aus welchem Fenster. Mit **derselben App** gehen auch Diktate aus einem anderen Tab, Chat oder Dokument der App mit, und Apps, deren Fenster keinen eigenen Titel haben, etwa Signal und WhatsApp, bekommen damit zum ersten Mal Kontext. Jedes Profil kann seine eigene Wahl haben.
- **Der Verlauf filtert nach App und nach Fenster.** Aus dem einen Feld für App, Fenstertitel oder Datei sind zwei geworden, **App** und **Fenstertitel oder Datei**. In einem aufgeklappten Eintrag sind App und Fenstertitel je ein eigener Link: Ein Klick zeigt nur die Diktate aus dieser App oder aus diesem Fenster.
- **Der Verlauf sagt, was aus dem Kontext wurde.** Ein nachbearbeiteter Eintrag sagt in der Zeile **Kontext:**, wie viele frühere Diktate mitgingen, aus diesem Fenster oder aus dieser App, oder warum keines. **Zeigen, was gesendet wurde** öffnet eine Anfrage jetzt in Teilen zum Aufklappen, etwa **Deine Anweisungen**, **Bekannte Begriffe**, **Kontext** und **Diktat**; mit einem Haken bei **Alles in einem Feld, genau wie gesendet** liest du sie am Stück.

## Außerdem neu

- **Ein Sharplight, das hängt, gibt nach 20 Sekunden nach.** Auf einem Mac mit Apple Silicon konnte ein Diktat mit Parakeet Ultra bis zu drei Minuten warten, bis transcribe.cpp übernahm, wenn Sharplight beim Laden des Modells hing. Jetzt wartet es 20 Sekunden.
- **Arabisch und Hebräisch: Die Uhrzeit bleibt hinter dem Namen des Modells** an einem geöffneten Verlaufseintrag. In 0.9.5 stand sie davor.
