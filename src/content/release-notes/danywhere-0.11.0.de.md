## Texte sammeln, dann diktieren (auf dem Mac)

- **Markiere einen Text in einer beliebigen App und drücke ⌃⇧T: Dein nächstes Diktat fügt ihn zusammen mit dem ein, was du sagst.** Du kannst auch nur eine Anweisung sagen: Sammle eine E-Mail mit **⌃⇧T**, drücke deine Anweisungstaste und sag „Übersetze das auf Englisch“. Das Ergebnis kommt dorthin, wo dein Cursor steht. Der gesammelte Text bleibt als deaktiviert liegen, damit du noch eine Anweisung dazu geben kannst.
- **Mit ⌃⇧C sammelst du einen Text, der dem Sprachmodell nur hilft, dich zu verstehen,** etwa die E-Mail, auf die du antwortest. Er geht mit jedem nachbearbeiteten Diktat mit, bis du ihn entfernst. **⌃⇧⌫** entfernt den zuletzt gesammelten Text.
- **Du siehst immer, was du gesammelt hast:** im Overlay, in der Menüleiste und unter **Grundeinstellungen › Nachbearbeitung › Bausteine**. Dort kannst du jeden Text auch verschieben und entfernen.
- **Das Sammeln braucht einen Mac und die Berechtigung Bedienungshilfen.** Unter Windows und Linux geht es noch nicht.

## Was sich mit dem Update ändert

- **Auf dem Mac kopiert ⌃⇧C nicht mehr die letzte Transkription, sondern sammelt jetzt Kontext.** **Letzte Transkription kopieren** steht weiter im Menü der Menüleiste. Willst du wieder eine Taste dafür, wähl eine für **Beenden ohne Einfügen** unter **App-Einstellungen › Allgemein › Tasten für die ganze App**. Hattest du dafür eine eigene Taste gewählt, behältst du sie.
- **Auf dem Mac liest ein Diktat nicht mehr, was du markiert hast.** Bisher konnte ein markierter Text als Kontext mitgehen, und eine Anweisung allein bearbeitete ihn. Jetzt gehen nur noch Texte mit, die du sammelst. Ist dort, wo dein Diktat hinkommt, ein Text markiert, ersetzt das Diktat ihn, so wie beim Tippen.
- **⌃⇧L, unter Windows und Linux Alt+Umschalt+L, wechselt jetzt das Profil statt der Wortliste.** Eine Wortliste wählst du in den Einstellungen oder im Menü der Menüleiste. Die Tasten für die ganze App sind jetzt in jedem Profil dieselben.
- **Neue Installationen beginnen mit einer einzigen Tastenkombination:** Antippen diktiert mit Nachbearbeitung, Halten fügt ein, was du gesagt hast, so wie es ist. Benutzt du DanyWhere schon, bleiben deine Start- und Endtasten, wie sie sind.

## Du siehst, wohin deine Worte gehen

- **Das Overlay zeigt es, während du diktierst.** Eine Wolke heißt, dass deine Aufnahme an einen Server geht. Ein Papierflieger mit einem Namen heißt, dass dein Text an jemand anderen geht, etwa an deinen Anbieter für die Nachbearbeitung. Zeig auf ein Zeichen und lies, wer den Text bekommt und wofür. Ohne Zeichen bleibt alles auf deinem Computer.
- **Auch die Einstellungen, das Menü der Menüleiste und die Fußzeile des Fensters sagen es,** in einem Satz mit dem Namen des Anbieters und, soweit bekannt, dem Land.
- **Der Verlauf sagt auch, wer deinen Text bekam, wenn nichts zurückkam,** und warum ein Diktat nicht transkribiert wurde.

## Namen und Wortlisten

- **Transkribiert Whisper auf dem Server von DanyWhere deine Diktate, kennt es jetzt deine Wortliste.** Versionen bis 0.10.1 schicken sie nicht mit; aktualisiere also, wenn du über den Server diktierst.
- **Die Nachbearbeitung ersetzt einen Namen, den du richtig gesagt hast, nur noch selten durch einen ähnlichen aus deiner Wortliste.** Sie bekommt jetzt nur die Einträge, die klingen wie etwas, das du gesagt hast. Dafür wird ein Name, der ganz anders geschrieben als gesprochen wird, unter Umständen nicht mehr berichtigt.
- **Die Einrichtung fragt, wie man deinen Namen schreibt,** und nimmt ihn in deine Wortliste auf, auf Wunsch mit weiteren Namen und Begriffen. Gefunden werden jetzt auch Namen mit Umlauten, Akzenten und Buchstaben anderer Schriften.

## Außerdem neu

- **Eine Anweisung, die einen Text braucht, fügt keinen Unsinn mehr ein, wenn keiner da ist.** „Übersetze das auf Englisch“ konnte als „Please translate this into English“ zurückkommen und ersetzen, was du markiert hattest. Jetzt wird nichts eingefügt, und DanyWhere sagt dir, warum.
- **Drückst du die Anweisungstaste, ohne vorher etwas zu sagen, kommen nur noch selten erfundene Wörter hinein.** Die Spracherkennung konnte sie aus der Stille oder aus dem Startton von DanyWhere machen. Drückst du die Taste während des Starttons oder bis 0,8 Sekunden danach, gilt alles davor als nicht gesagt, auch ein sehr schnelles Wort. Drückst du sie später, kann ein Geräusch noch ein falsches Wort bringen. Sag nach der Anweisungstaste auch wirklich eine Anweisung: Sagst du nichts, können erfundene Wörter statt deines Textes kommen.
- **Auch ein Diktat, in dem du nichts sagst, fügt seltener etwas ein,** und ein Text, der für seine kurze Aufnahme viel zu lang ist, wird verworfen.
- **Nach einem Diktat ist deine Zwischenablage wieder, wie sie war,** samt formatiertem Text, Bildern und Dateien. Unter Linux mit GNOME auf Wayland kommen nur Text und Bilder zurück.
- **Ein Diktat steht im Verlauf, sobald seine Aufnahme endet.** So geht es nicht verloren, wenn DanyWhere beendet wird, bevor der Text da ist. Leise Aufnahmen spielt der Verlauf lauter ab.
- **Ist dein Mikrofon zu leise,** hebt **Mikrofonpegel anheben** unter **Ton** es an, während du diktierst. Am Anfang ist das aus.
- **App-Einstellungen › Speicher listet deine Sprachmodelle** mit ihrer Größe, und du kannst sie dort löschen.
- **Bewirken Tasten nichts, sagt DanyWhere, warum,** in der Einrichtung und während der Arbeit: etwa, weil du sie zu kurz gehalten hast oder weil unter Windows ein Programm vorn ist, das als Administrator läuft.
- **Lehnt der Server von DanyWhere eine Anmeldung ab, die noch gilt, erneuert DanyWhere sie von selbst** und schickt dein Diktat noch einmal. Auch eine falsch gehende Uhr an deinem Computer führt nicht mehr dazu, dass du abgewiesen wirst.
- **Auf dem Mac beginnt ein kurzes Antippen eine Aufnahme und beendet sie nicht mehr sofort,** auch während eine andere App die Tastatur sperrt.
- **Unter Linux startet das rpm auch auf Fedora 45.** Das Loslassen der Haltetaste beendet die Aufnahme auch dann, wenn DanyWhere noch den vorigen Text einfügt.
