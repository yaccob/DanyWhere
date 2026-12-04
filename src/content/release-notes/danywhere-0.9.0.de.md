## Ein KI-Modell auf diesem Computer, jetzt auch unter Windows und Linux

Die Nachbearbeitung kann jetzt auch unter Windows und Linux auf deinem eigenen Computer laufen, nicht nur auf einem Mac mit Apple Silicon: Ab 16 GB Arbeitsspeicher bietet die Einrichtung Gemma 4 12B an. **Herunterladen und einrichten** lädt es einmal herunter (6,5 GB), und DanyWhere betreibt es selbst, sodass deine Texte den Computer nie verlassen. Sonst ist nichts zu installieren.

- **Unter Windows und Linux** läuft das Modell auf der Grafikkarte, oder langsamer auf dem Prozessor, wo DanyWhere keine Grafikkarte nutzen kann. Nach dem Herunterladen prüft DanyWhere, ob das Modell in den Arbeits- und Grafikspeicher passt; passt es nicht oder fehlt dem Prozessor AVX2, wie manchen älteren oder günstigen, sagt die Einrichtung das und bietet stattdessen einen eigenen Server an.
- **Intel-Macs** bekommen kein eigenes Modell; dort geht ein Server, den du betreibst, etwa Ollama oder LM Studio.
- **Einmal vorbereitet, im Hintergrund.** Nach dem Herunterladen und nach einem Update von DanyWhere oder des Systems bereitet DanyWhere das Modell einmal vor, nie während einer Aufnahme, damit die Nachbearbeitung später nicht darauf warten muss.
- **Im Voraus geladen.** Das Modell lädt, wenn DanyWhere in einem Profil startet, das es nutzt, und wenn du zu so einem Profil wechselst, von Hand oder durch die App, die vorn ist, nicht erst beim Start einer Aufnahme. Nach 30 Minuten ohne Anfrage gibt es den Arbeitsspeicher weiterhin frei.
- **Auf einem Mac mit Apple Silicon** bleibt ein schon heruntergeladenes Modell und läuft mit der neuen Engine; DanyWhere bereitet es nach dem Update einmal vor.

## Außerdem neu

- Der Start des Modells auf diesem Computer zählt nicht mehr zum Zeitlimit der Nachbearbeitung: Das Limit zählt ab dem Moment, in dem das Modell bereit ist, sodass das erste Diktat nach einer Pause nicht ohne Nachbearbeitung bleibt, weil das Modell eine Weile zum Laden brauchte.
