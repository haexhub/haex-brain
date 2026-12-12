// Pendulum state: angle in radians, angular velocity in radians per second.
const G = 9.81; // m/s^2
const LENGTH = 1.0; // m

function acceleration(angle) {
  return -(G / LENGTH) * Math.sin(angle);
}

// One velocity-Verlet step. Returns a new state; the argument is not modified.
export function step(state, dt = 0.01) {
  const a0 = acceleration(state.angle);
  const angle = state.angle + state.omega * dt + 0.5 * a0 * dt * dt;
  const omega = state.omega + 0.5 * (a0 + acceleration(angle)) * dt;
  return { angle, omega };
}
