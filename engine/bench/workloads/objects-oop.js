// Constructors, prototype methods, field reads and writes, polymorphic calls.
function Shape(w, h) { this.w = w; this.h = h; }
Shape.prototype.area = function () { return this.w * this.h; };
function Sq(s) { Shape.call(this, s, s); }
Sq.prototype = Object.create(Shape.prototype);
Sq.prototype.area = function () { return this.w * this.w; };
var shapes = [];
for (var i = 0; i < 20000; i++) shapes.push(i % 3 === 0 ? new Sq(i % 17) : new Shape(i % 13, i % 7));
var total = 0;
for (var r = 0; r < 12; r++) for (var k = 0; k < shapes.length; k++) total += shapes[k].area();
total
