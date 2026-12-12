# pendulum-sim

A tiny pendulum simulation used to test energy conservation.

## Usage

Call `step(state, dt)` repeatedly. The function returns a new state and
never modifies its argument. The default time step is 0.01 s.

## Limits

The Verlet integrator keeps the energy error bounded. The library does not
support damping; a damped pendulum needs a different integrator.
