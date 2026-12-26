// Build records, serialize them, parse them back and read the fields: the shape of a host message.
var total = 0;
for (var r = 0; r < 60; r++) {
  var items = [];
  for (var i = 0; i < 200; i++) {
    items.push({ id: i, name: "item-" + i, price: (i * 7 + r) % 101 + 0.5, tags: ["a", "b" + (i % 5)], live: i % 3 === 0, extra: null });
  }
  var text = JSON.stringify({ round: r, items: items });
  var back = JSON.parse(text);
  for (var j = 0; j < back.items.length; j++) {
    var it = back.items[j];
    if (it.live) total += it.price + it.tags.length + it.name.length;
  }
  total += text.length;
}
total
