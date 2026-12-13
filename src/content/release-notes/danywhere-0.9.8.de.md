## Bestehende Installationen kommen auf den Server von DanyWhere

- **Ein Angebot nach dem Update.** Diktiert dein DanyWhere auf diesem Computer, zeigt es nach dem Update einmal **Diktieren über den Server von DanyWhere**. **Mit Google anmelden** meldet dich an wie in der Einrichtung, und DanyWhere sagt dir Bescheid, sobald du freigeschaltet bist. **Später** lässt alles, wie es ist; anmelden kannst du dich auch später, unter **App-Einstellungen › Server**.
- **Den Platz deiner Sprachmodelle freigeben.** Hast du Sprachmodelle heruntergeladen, hat das Angebot das Kästchen **Heruntergeladene Sprachmodelle löschen**, mit dem Platz, den sie belegen. Es ist aus, solange du es nicht ankreuzt, und die Modelle gehen erst, wenn du über den Server diktierst. Ein Modell, das eines deiner Profile gewählt hat, bleibt.
- **Angemeldet heißt über den Server diktieren.** Eine beim Server von DanyWhere angemeldete App behielt bisher ein hier heruntergeladenes Sprachmodell, so dass deine Diktate unbemerkt auf diesem Computer bleiben konnten. Bist du angemeldet, wechselt DanyWhere jetzt einmal zum Sprachmodell des Servers für deine Sprachen. Ein Modell des Servers, das du gewählt hast, bleibt, ebenso ein Modell, das du danach wählst.
- **Wo dein Diktat transkribiert wird.** Eine Zeile im Menü des Tray-Symbols und unten im Hauptfenster sagt es jetzt: **Diktat über den Server von DanyWhere**, **Diktat lokal** mit dem Namen des Modells, oder eine Warnung wie **⚠ Server nicht verbunden: Diktate warten im Verlauf**, wenn kein Sprachmodell von dir auf diesem Computer ist. Ein Klick auf die Zeile öffnet die Seite **Server**.

## Nachbearbeitung über den Server von DanyWhere

- **Eine gesprochene Anweisung geht vor, bei jedem Anbieter.** Eine Anweisung, die du sprichst, etwa „übersetz das ins Englische“, wurde bei langen Diktaten, die der Server von DanyWhere nachbearbeitete, oft übergangen. Jeder Anbieter, die eigenen Modelle von DanyWhere wie die Cloud-Anbieter, bekommt sie jetzt vor deinen Prompts und nach deinem Diktat noch einmal. Auf dem Server wurden lange Diktate 16 von 16 Mal übersetzt, vorher 0 von 8 Mal.
- **Lange Diktate werden wieder nachbearbeitet.** Der Server von DanyWhere beendete jede Antwort nach 1024 Tokens, über die ein Diktat von ein paar Minuten kommen kann, und eine abgeschnittene Antwort fügt DanyWhere nicht ein, so dass ein solches Diktat blieb, wie du es gesprochen hattest. Jetzt gibt DanyWhere dem Server so viel Raum, wie das Diktat braucht, wie seinem lokalen Modell, und mit dem Zeitlimit ab Werk wartet es auf ein langes Diktat länger.
- **Spanisch und Japanisch besser aufgeräumt.** Auf dem Server bekommt Gemma 4 26B den Prompt ab Werk von DanyWhere jetzt auf Spanisch und auf Japanisch, der Füllwörter wie „o sea“ oder まあ zuverlässiger entfernt als der englische. DanyWhere entscheidet das nach dem Modell, das die Arbeit macht, auch wenn dein Profil noch einen anderen Anbieter nennt.
- **Früher.** Die Nachbearbeitung über einen Sharplight Server nutzt jetzt die Verbindung, die DanyWhere ohnehin zum Server offen hält. Das spart 0,1 bis 0,2 s, wann immer die letzte Nachbearbeitung mehr als 30 s her ist.

## Jede Endtaste kann mit einem eigenen Prompt nachbearbeiten

- **Ein Prompt je Endtaste.** Im Editor einer End- oder Haltetaste bietet **Prompt** neben **Nachbearbeiten** **Nur die Prompts des Profils**, wie bisher, oder einen Prompt aus deiner Sammlung. Er kommt zu den Prompts des Profils, an der Stelle einer gesprochenen Anweisung, und gewinnt, wo sie sich widersprechen. Wer einen wählt, hakt **Nachbearbeiten** an.
- **Was folgt, auf einen Blick.** Die Zeile einer Endtaste zählt ihre Schritte jetzt in der Reihenfolge auf, in der sie laufen, zum Beispiel **Nachbearbeiten: Formal ▸ Einfügen**, danach, was sie anhängt. Ein Prompt, der aus der Sammlung gelöscht wurde, erscheint als **Prompt fehlt**.
- **Mehrere Tastendrücke.** **Anhängen** nimmt mehrere Tastendrücke nacheinander, etwa Tab, dann Enter. **Keine Taste** nimmt einen heraus.
- **Mit demselben Prompt wiederholt.** Transkribierst du ein Diktat im **Verlauf** noch einmal oder bearbeitest es dort noch einmal nach, bekommt es den Prompt der Endtaste, mit der es diktiert wurde. Ein Prompt, den du dort wählst, oder eine Anweisung, die du tippst, tritt an seine Stelle.
- **Unter Linux** sagt eine Endtaste, deren Tastenkombination keine Start- oder Haltetaste hat, jetzt in ihrer Zeile, dass sie dort nicht wirkt.

## Das Sprachmodell des Servers erfährt deine Sprache, wo es sie braucht

Bei **Automatisch** überließ DanyWhere die Sprache bisher jedem Sprachmodell, das sie selbst erkennen kann. Jetzt sagt es einem Modell des Servers die Sprache, wann immer die Modellliste des Servers sagt, dass dieses Modell sie braucht. Auf dem Server von DanyWhere betrifft das Qwen3-ASR, das Japanisch schreibt. Mit einer gesprochenen Sprache bekommt es diese. Mit mehreren wählt die Spracherkennung von DanyWhere unter ihnen.

## Außerdem neu

- **Sharplight 0.6.0-alpha.1721 in beiden Helfern,** dem für die Live-Vorschau und die Spracherkennung durch Sharplight und dem für das lokale Nachbearbeitungsmodell. Auf Computern mit Windows und Linux, deren Grafik im Prozessor steckt und auf denen Sharplight mit Vulkan rechnet, kostet eine Eingabe neuer Länge etwas weniger Zeit. Auf Macs ändert sich nichts.
- **Ein genaueres Log.** Das Log von DanyWhere gibt seine Zeiten auf die Millisekunde an und hat je Nachbearbeitung eine Zeile, die sagt, wie lange sie dauerte. Deinen Text schreibt es nie hinein.
