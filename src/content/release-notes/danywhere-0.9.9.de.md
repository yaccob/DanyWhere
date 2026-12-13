## Stumm ab dem Druck auf die Tastenkombination

- **Stumm, bevor das Mikrofon öffnet.** Mit **Während Aufnahme stummschalten** wurde dein Computer bisher erst stumm, wenn das Mikrofon schon offen war; was in der ersten Sekunde oder zwei lief, konnte so in dein Diktat geraten. Jetzt verstummt er, sobald du eine Start- oder Haltetaste mit Strg, Alt oder Cmd drückst: auf einem Mac 7 bis 28 ms nach dem Tastendruck. Eine Haltetaste ohne eine dieser Tasten schaltet stumm, sobald DanyWhere erkennt, dass du sie hältst; ein kurzes Antippen schaltet nie stumm.
- **Den Startton hörst du weiter.** DanyWhere hebt die Stummschaltung für den Startton auf und setzt sie gleich danach wieder.
- **Nichts bleibt versehentlich stumm.** Öffnet sich das Mikrofon nicht oder brichst du ab, während es öffnet, kommt der Ton zurück.
- **Unter macOS** schaltet DanyWhere jetzt direkt über Core Audio stumm statt über zwei AppleScript-Aufrufe.
