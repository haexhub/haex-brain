# Praxistest im Vault

Du brauchst nur [Messung A](messung-a.txt) und [Messung B](messung-b.txt).
Beide beschreiben dasselbe erfundene Pendel. Die zweite Messung widerspricht der ersten.
Ziel ist, dass du den Unterschied später in einem neuen Chat selbst prüfen kannst.

## Einmal vorbereiten

1. Öffne einen leeren Test-Vault mit der integrierten Assistenz und einem Modell mit Werkzeugaufrufen. Verwende den normalen Chat außerhalb des Planungsmodus. Bei einem externen Modell können auch Dateipfade an den Anbieter gehen.
2. Suche in den Einstellungen nach **Wissensbasis** und trage unter **Erlaubte Quellen** die beiden vollständigen lokalen Dateipfade einzeln ein. Du kannst die Dateien direkt aus diesem Ordner verwenden. Du brauchst keine privaten Dokumente.
3. Ersetze in den Nachrichten unten »Pfad A« und »Pfad B« durch genau diese Pfade. Erlaube der Assistenz das Lesen, Vorschlagen und die von dir bestätigten Aktionen der Wissensbasis. Prüfe jede Bestätigung vor dem Ausführen.

## Erster Chat – Beleg und Wissenslücke

> Lege für Physik die Seite Pendel an. Übernimm aus »Pfad A« den Messwert als strukturierte Aussage mit dem wörtlichen deutschen Zitat „Das Pendel hat die Masse 0,50 kg.“ Verwende als Gegenstand Pendel, als Eigenschaft mass und als Einheit kg. Der Messwert ist unabhängig vom Bezugsrahmen. Zeige mir den Status des Vorschlags.

Erwartet werden eine Nachfrage vor dem Anlegen der Seite und der Status `integrated`.

> Frage nur die Wissensbasis nach „Masse“. Zeige mir mit brain_where_from das Originalzitat und die Quelle. Frage danach separat nach „Welche Farbe hat Schnee?“. Wenn ein Beleg fehlt, sag es mir.

Prüfe, ob das Zitat Zeichen für Zeichen zu A passt und die zweite Frage als unbelegt erkennbar ist.

## Zweiter Chat – Widerspruch

Öffne einen neuen Chat im selben Vault. Frage zuerst nach der Masse und prüfe, ob A wiedergefunden wird.

> Übernimm für Physik auf der Seite Pendel aus »Pfad B« den Messwert als strukturierte Aussage mit dem wörtlichen deutschen Zitat „Das Pendel hat die Masse 0,70 kg.“ Verwende als Gegenstand Pendel, als Eigenschaft mass und als Einheit kg. Der Messwert ist unabhängig vom Bezugsrahmen. Zeige mit brain_disagreements alle offenen Widersprüche mit beiden Zitaten und Dateipfaden. Lass die Entscheidung offen.

Prüfe, ob genau ein offener Widerspruch mit 0,50 kg aus A und 0,70 kg aus B erscheint.
Falls die Assistenz nur Fließtext gespeichert hat, halte das als Fehler fest. Das technische Beispiel für die erwartete Eingabe steht in [story1_tests.rs](../../crates/brain-kb/tests/story1_tests.rs).

## Dritter Chat – eigene Entscheidung

> Zeige mir zuerst den offenen Widerspruch. Ich entscheide mich für die Aussage aus Messung B. Mein Grund lautet „B ist die Referenzmessung für diesen Test“. Speichere diese Entscheidung mit brain_decide erst nach meiner Bestätigung.

Prüfe vor der Bestätigung, ob die ausgewählte Aussage wirklich aus B stammt. Fragt die Assistenz im Chat nach, statt gleich die Freigabe anzuzeigen, antworte:

> Ja, speichere die Entscheidung so.

Wähle dann in der Freigabe **Erlauben**. Schicke die nächste Nachricht erst, wenn die Entscheidung gespeichert ist.

> Zeige mir mit brain_disagreements und settled=true die Entscheidung, meinen Grund und die beiden ursprünglichen Belege.

Beide Belege sollen erhalten bleiben. Die Entscheidung dokumentiert deine Auswahl.

## Für den Alltag

Notiere die Ergebnisse lokal. Lass private Inhalte und Dateipfade aus Fehlerberichten heraus.

| Datum und Vault-Version | Frage oder Schritt | Beleg wiedergefunden? | Fehlalarm oder übersehener Widerspruch? | Wo musstest du eingreifen? |
| --- | --- | --- | --- | --- |
| | | | | |

Wenn die drei Schritte funktionieren, probiere im Alltag eine eigene, unkritische Quelle und eine Frage aus, die du ohnehin klären wolltest. Stelle sie später erneut in einem frischen Chat. Der vorbereitete Versuch allein belegt noch keine tägliche Nutzung.
