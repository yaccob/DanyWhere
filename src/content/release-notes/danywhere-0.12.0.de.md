## Dein Workflow als Bild

- **Die Seite Workflow zeigt, was deine Tasten tun:** die Zustände, in denen DanyWhere sein kann, und die Übergänge zwischen ihnen. Jeder Übergang sagt, welche Taste von einem Zustand zum nächsten führt und was dabei geschieht. Klick einen Übergang oder Zustand an, um ihn zu ändern, eine Taste hinzuzufügen oder eine zu entfernen. Jede Änderung gilt sofort.
- **Deine Taste bestimmt, was mit deinem Text geschieht.** Du kannst eine eigene Taste hinzufügen, die einen anderen Prompt benutzt oder nach dem Text ↩ drückt und die Nachricht abschickt; das Rezept steht im Handbuch unter **Start-, Halte-, Anweisungs- und Endtasten**. Was eine Taste tut, stellst du nur für sie ein; deine anderen Tasten bleiben, wie sie sind. Ein Übergang, dem noch etwas fehlt, etwa das Ende seiner Aufnahme, läuft nicht und sagt, was fehlt.
- **Tasten können auch umschalten, ohne aufzunehmen.** Nach dem Druck bedeuten deine anderen Tasten etwas anderes, bis du zurückschaltest oder die Taste loslässt. Das Overlay und das Menü in der Menüleiste zeigen den Zustand mit seinem Namen.
- **Beim Ausprobieren geht nichts verloren:** **Rückgängig** nimmt deine Änderungen eine nach der anderen zurück, **Voriger Stand** holt den Workflow von vor der letzten zurück, auch nach einem Neustart, und **Vorlage …** gibt dir einen ganzen Workflow für den Anfang. **Finden** führt dich zu einem Übergang, über ein Wort oder über einen Druck auf seine Taste. Das ganze Bild lässt sich auch mit der Tastatur bedienen.

## Fenster für das, was du tust

- **DanyWhere öffnet mit dem Verlauf.** In einem breiten Fenster steht der gewählte Eintrag mit allen Fassungen neben der Liste. Einstellungen und Handbuch haben eigene Fenster.
- **Der Editor (⌘3, unter Windows und Linux Strg+3) ist ein Fenster zum Tippen und Diktieren.** Dein Text bleibt dort, bis du ihn leerst, auch nach einem Neustart.
- **⌘+, ⌘− und ⌘0 (unter Windows und Linux mit Strg) machen jedes Fenster größer, kleiner und wieder normal.** Auf einem Mac hat DanyWhere eine eigene Menüleiste.
- **Auf einem Mac öffnen sich die Fenster dort, wo du gerade bist,** auch über einem anderen Programm im Vollbild. Bei mehreren Bildschirmen können sie auf einem anderen aufgehen als auf dem, an dem du gerade arbeitest.

## Texte sammeln, auch unter Windows und Linux

- **Markier in einer App einen Text und drück Alt+Umschalt+X: Dein nächstes Diktat fügt ihn zusammen mit dem Gesagten ein.** Mit **Alt+Umschalt+C** sammelst du einen Text, der nur dem Sprachmodell hilft, dich zu verstehen, etwa die E-Mail, auf die du antwortest.
- **Unter Windows gibt manche App ihre Markierung nicht heraus.** DanyWhere sagt es dann; kopier den Text zuerst und drück noch einmal. Passwörter und ausgenommene Apps nimmt DanyWhere nie.
- **Unter Linux geht das mit X11 und mit Wayland-Desktops, die die Markierung teilen** (KDE Plasma, Sway und andere). GNOME mit Wayland lässt Apps sie nicht lesen. Unter Wayland erkennt DanyWhere nicht, aus welcher App ein Text kommt; **Ausgenommene Apps** gelten dort deshalb nicht.

## Updates

- **DanyWhere sagt dir, wenn es eine neue Version gibt, und zeigt vor dem Installieren, was seit deiner neu ist.** Du installierst sie gleich oder später. Läuft gerade ein Diktat, wartet DanyWhere auf sein Ende. Mit **Erst beim nächsten Start installieren** installiert es die neue Version, wenn du es beendest.
- **Ein Download, der stehen bleibt, scheitert nach einer Minute und lässt sich neu beginnen.** Bisher konnte er endlos warten.
- **Aktualisierst du mit Homebrew, apt oder dnf, startet ein Knopf DanyWhere in der neuen Version.** Benutzt du seine Fenster gerade nicht, startet es von selbst neu. In beiden Fällen wartet es, bis dein Diktat fertig ist.
- **Unter Windows startet ein Update mit dem MSI den Computer nie von selbst neu.**

## Was sich mit dem Update ändert

- **Deine Tasten stehen jetzt auf der Seite Workflow und tun, was sie vorher taten.** Die Seiten für die Tasten, für die Frage, wann nachbearbeitet wird, und für die Werte eines Profils gibt es nicht mehr; alles davon steht im Workflow, für die Grundeinstellungen und für jedes Profil. Töne, Overlay und Einfügemethode findest du dort hinter **Vorgaben …**.
- **Was du während eines Diktats tippst, kommt nach dessen Text an,** in der getippten Reihenfolge. Das geht auf einem Mac mit der Freigabe für die Bedienungshilfen und unter Linux mit **Tastatur direkt lesen**; sonst geht das Getippte sofort an die App. Den Schalter **Getipptes nachschicken** gibt es nicht mehr: In deinem Workflow hat jedes Ende eines Diktats die Aktion **alles bisher Gedrückte anhängen**, auch wenn der Schalter aus war. Nimmst du sie an einem Ende weg, wird verworfen, was du vor diesem Ende tippst; nimmst du sie überall weg, geht es sofort an die App.
- **Eine Tastenkombination wie ⌃Leertaste endet, wenn du die Leertaste loslässt,** nicht schon mit ⌃. Hältst du sie zum Diktieren, darfst du ⌃ früher loslassen.
- **Hältst du eine Taste zum Diktieren, endet die Aufnahme beim Loslassen,** auch wenn du inzwischen in eine App gewechselt bist, deren Profil diese Taste nicht benutzt. Was mit dem Text geschieht, sagt das Profil der App vorn.
- **Unter Windows und Linux kopiert Alt+Umschalt+C nicht mehr dein letztes Diktat, sondern sammelt Kontext.** Willst du wieder eine Taste zum Kopieren, wähl eine für **Beenden ohne Einfügen** unter **App-Einstellungen › Allgemein › Tasten für die ganze App**. Hattest du dafür eine eigene Tastenkombination gewählt, bleibt sie. Unter Linux mit GNOME und Wayland kopiert Alt+Umschalt+C weiterhin.
- **Letzte Transkription kopieren steht nicht mehr im Menü der Menüleiste.** Dort steht jetzt **Verlauf öffnen**, und aus dem Verlauf lässt sich jeder Eintrag kopieren.

## Außerdem neu

- **Verlauf:** Wähl die App, das Fenster oder das Profil, deren Diktate du sehen willst. **Leeren …** löscht alle Einträge, alte oder nur die Aufnahmen, und du kannst es zehn Sekunden lang zurücknehmen; eine gelöschte Fassung kommt genauso zurück. Steht ein Diktat bei der falschen App oder dem falschen Fenster, ordnest du es der richtigen zu. Beendest du DanyWhere mitten in einer Aufnahme, steht sie beim nächsten Start im Verlauf.
- **Unter jedem Prompt sagt ein Satz, was DanyWhere außer ihm mitschickt.** Klick auf einen Teil, um den genauen Wortlaut zu lesen.
- **Fällt ein Server aus, kommt der Text schneller.** Bricht die Verbindung während eines Diktats ab oder ist der Server überlastet, übernimmt nach rund vier Sekunden die Spracherkennung auf deinem Computer; bisher konnte es eine Minute dauern.
- **Wechselst du in eine App, deren Profil auf diesem Computer erkennt, hört der Server nichts mehr, solange diese App vorn ist.** Das gilt auch mitten im Diktat: Die Live-Wörter bleiben dann stehen, und am Ende bekommst du trotzdem alles, was du gesagt hast.
- **Der Startton und das Geräusch eines Raums werden nur noch selten zu Wörtern,** wenn du mit einer Anweisung beginnst oder nichts sagst.
- **Namen:** Passt ein Nachname auf zwei Personen in deinem Kontext oder sagst du nur den Nachnamen, ergänzt DanyWhere nur noch selten einen Vornamen, der falsch sein kann.
- **Unter Linux mit Wayland kommen Diktate auch in Programmen an, die mit GTK 3 gebaut sind.** Bisher sagte der Verlauf „eingefügt“, und nichts war da.
- **Tasten heißen so, wie sie auf deiner Tastatur beschriftet sind.** Auf einer deutschen Tastatur steht jetzt Z statt Y und Ö statt „;“. Was die Tasten tun, bleibt gleich.
- **Unter Windows und Linux nehmen die Tastenfelder die Taste auf, die du auf einer deutschen oder französischen Tastatur drückst.** Strg+Z wurde dort zu Strg+Y. Rücktaste und Entf sind auf jedem System zwei verschiedene Tasten.
- **Auf einem Mac sagt DanyWhere, welche deiner Tasten nicht wirken, solange ein Passwortfeld die Tastatur hält.** Tastenkombinationen mit ⌃ oder ⌘ gehen weiter.
- **Wechselst du zu einem Fenster auf einem anderen Bildschirm, wandert das Overlay mit,** auf einem Mac und unter Windows.
- **Gemma 4 26B läuft auch auf deinem eigenen Computer,** wenn seine Grafik genug Speicher hat. Die Einrichtung beginnt mit dem Server von DanyWhere, wenn Spracherkennung und Nachbearbeitung nicht beide auf deinen Computer passen.
- **App-Einstellungen › Speicher › Alle Einstellungen zurücksetzen …** entfernt deine Profile und stellt Tasten, Workflow und Einstellungen auf den Stand ab Werk; vorher legt DanyWhere eine Sicherung an, aus der du alles wiederherstellen kannst. Verlauf, Wortlisten, eigene Prompts, API-Schlüssel und Anmeldungen bleiben. **Problem melden …** unter **Info** füllt Version und System für dich aus; du siehst alles, bevor etwas hinausgeht.
- **Auf einem Mac behält Im Dock zeigen das Symbol von DanyWhere auf Wunsch immer im Dock.** Das Schließen des Fensters beendet DanyWhere nicht.

## Lizenz

- **Ab dieser Version steht DanyWhere unter der [Functional Source License (FSL-1.1-MIT)](https://github.com/yaccob/DanyWhere/blob/danywhere-v0.12.0/LICENSE).** Du darfst es kostenlos nutzen, auch beruflich, und den Quellcode lesen, ändern und weitergeben; nur ein konkurrierendes kommerzielles Produkt oder einen solchen Dienst darf niemand daraus machen. Zwei Jahre nach dem Erscheinen gilt für eine Version die MIT-Lizenz.
- **Versionen bis 0.11.1 bleiben unter der MIT-Lizenz,** ebenso, was von Handy stammt.
