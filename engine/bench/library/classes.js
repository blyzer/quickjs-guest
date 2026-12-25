// A class hierarchy: construction, fields, private state, super calls, getters and a static.
// In a block: the runner runs a program again in one QuickJS session, where a top-level class
// cannot be declared twice.
{
class Shape {
  #id;
  static made = 0;
  constructor(id) { this.#id = id; Shape.made++; }
  get id() { return this.#id; }
  area() { return 0; }
  describe() { return this.area() + this.id; }
}
class Rect extends Shape {
  constructor(id, w, h) { super(id); this.w = w; this.h = h; }
  area() { return this.w * this.h; }
}
class Square extends Rect {
  constructor(id, s) { super(id, s, s); }
  describe() { return super.describe() + 1; }
}
class Circle extends Shape {
  radius = 1;
  constructor(id, r) { super(id); this.radius = r; }
  area() { return 3 * this.radius * this.radius; }
}
var total = 0;
for (var r = 0; r < 40; r++) {
  var shapes = [];
  for (var i = 0; i < 600; i++) {
    shapes.push(i % 3 === 0 ? new Rect(i, i % 7, i % 11) : i % 3 === 1 ? new Square(i, i % 5) : new Circle(i, i % 4));
  }
  for (var j = 0; j < shapes.length; j++) total += shapes[j].describe();
}
total * 100000 + Shape.made
}
