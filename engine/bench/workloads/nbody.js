// The n-body kernel: objects with numeric fields, Math.sqrt, float arithmetic in nested loops.
function Body(x, y, z, vx, vy, vz, m) { this.x = x; this.y = y; this.z = z; this.vx = vx; this.vy = vy; this.vz = vz; this.mass = m; }
var bodies = [
  new Body(0, 0, 0, 0, 0, 0, 39.47),
  new Body(4.84, -1.16, -0.10, 0.606, 2.81, -0.02, 0.037),
  new Body(8.34, 4.12, -0.4, -1.01, 1.82, 0.008, 0.011),
  new Body(12.89, -15.11, -0.22, 1.08, 0.868, -0.01, 0.0017),
  new Body(15.37, -25.9, 0.179, 0.979, 0.594, -0.034, 0.002)
];
function advance(dt) {
  var n = bodies.length;
  for (var i = 0; i < n; i++) {
    var a = bodies[i];
    for (var j = i + 1; j < n; j++) {
      var b = bodies[j];
      var dx = a.x - b.x, dy = a.y - b.y, dz = a.z - b.z;
      var d2 = dx * dx + dy * dy + dz * dz;
      var mag = dt / (d2 * Math.sqrt(d2));
      a.vx -= dx * b.mass * mag; a.vy -= dy * b.mass * mag; a.vz -= dz * b.mass * mag;
      b.vx += dx * a.mass * mag; b.vy += dy * a.mass * mag; b.vz += dz * a.mass * mag;
    }
  }
  for (var k = 0; k < n; k++) { var c = bodies[k]; c.x += dt * c.vx; c.y += dt * c.vy; c.z += dt * c.vz; }
}
for (var s = 0; s < 20000; s++) advance(0.01);
var e = 0;
for (var q = 0; q < bodies.length; q++) e += bodies[q].mass * (bodies[q].vx * bodies[q].vx + bodies[q].vy * bodies[q].vy + bodies[q].vz * bodies[q].vz);
Math.round(e * 1e6)
