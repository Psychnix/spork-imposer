# Engine-Backlog

> Angelegt in M6b von Opus. Hier stehen Anforderungen an `spork-engine`, `spork-pdf`, `spork-model` und `spork-exports`, die Block B (M7–M13, Sonnet) braucht, aber nicht selbst umsetzen darf (CLAUDE.md, Plan 10 Block B). Abgearbeitet wird der Backlog in M14 (Opus) oder früher über eine Opus-Eskalation, wenn ein Eintrag die Arbeit blockiert.

## Regeln
- Jeder Eintrag ist eine Anforderung: Arbeitsschritt, Eingabe, erwartetes Ergebnis, Abnahmetest. Dazu der Meilenstein, der den Eintrag braucht, und die Übergangslösung bis dahin.
- Sonnet trägt neue Einträge mit der nächsten freien Nummer ein und ändert bestehende nicht. Opus setzt den Status und verweist auf den Commit.
- Reine DTO-Ergänzungen mit Tests (neue Felder in Ausschnitten oder Einstellungen, ohne neue Berechnung) brauchen keinen Eintrag.
- Status: `offen`, `in Arbeit`, `erledigt (<commit>)`, `abgelehnt (<Grund>)`.

## Einträge

### E1 – Anlage- und Greiferkante je Bogenseite
- **Status:** offen
- **Braucht:** M8 (Canvas, Einblendung `gripper`, `ui/canvas.md` 4).
- **Arbeitsschritt:** Der Benutzer blendet im Bogenmodus den Greiferrand ein und schaltet zwischen Vorder- und Rückseite um.
- **Eingabe:** Ein Layout mit `sheet.side_lay` und `sheet.gripper` und jeder Druckart aus `WorkStyle`.
- **Erwartetes Ergebnis:** Jede `Surface` des `ImposedSheet` nennt die Kante des Greiferrands und die Seite der Anlage, wie sie auf dieser Bogenseite im Bogenkoordinatensystem liegen (neue Felder, z. B. `gripper_edge` und `side_lay_edge` vom Typ `spork_geom::Edge`). Die Werte folgen aus `sheet.side_lay` und der Druckart (`WorkStyle::back_transform`): wird der Bogen über die senkrechte Achse gewendet, wechselt die Anlage die Seite; über die waagerechte Achse (Umstülpen, Schön- und Widerdruckmaschine) wechselt die Greiferkante. Das Canvas zeichnet beides nur aus diesen Feldern; die App rechnet keine Druckart nach.
- **Abnahmetest:** Je Druckart ein Engine-Test mit linker und rechter Anlage, der beide Kanten für Vorder- und Rückseite prüft; dazu ein Golden-Test, dessen JSON die neuen Felder enthält. Die Schema-Datei (`cargo xtask gen-schema`) ist aktualisiert.
- **Übergang bis dahin:** Das Canvas zeigt die Anlage nur auf der Vorderseite aus `layout.sheet.side_lay` und den Greiferrand unten.
