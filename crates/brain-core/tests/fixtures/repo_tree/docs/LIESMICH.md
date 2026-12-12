# pendulum-sim

Eine kleine Pendelsimulation, mit der die Energieerhaltung getestet wird.

## Benutzung

Rufe `step(state, dt)` wiederholt auf. Die Funktion liefert einen neuen
Zustand und verändert ihr Argument nicht. Die Standardschrittweite beträgt
0,01 s.

## Grenzen

Der Verlet-Integrator hält den Energiefehler beschränkt. Die Bibliothek
unterstützt keine Dämpfung; ein gedämpftes Pendel braucht ein anderes
Verfahren.
