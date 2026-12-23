const assert = require("node:assert/strict");
const test = require("node:test");
const look = require("../assets/rich-report/chart-look.js");

test("chart labels follow the post's text and stay readable", () => {
  assert.equal(look.labelSize(18), 15);
  assert.equal(look.labelSize(10), 12);
  assert.equal(look.labelSize(28), 22);
  const option = {fontSize: 12, rich: {small: {fontSize: 8, lineHeight: 10}}, source: [{fontSize: 1}]};
  look.scaleText(option, 18);
  assert.equal(option.fontSize, 18);
  assert.ok(option.rich.small.fontSize >= 16);
  assert.equal(option.source[0].fontSize, 1);
});

test("one title moves to the frame's head; several stay in the chart", () => {
  const one = {title: {text: "매출\n추이", subtext: "조원"}};
  assert.deepEqual(look.takeTitle(one, one), {text: "매출 추이", subtext: "조원"});
  assert.equal(one.title, undefined);
  const two = {title: [{text: "a"}, {text: "b"}]};
  assert.equal(look.takeTitle(two, two), null);
  assert.equal(two.title.length, 2);
});

test("values stand on a short single bar series only, and never over the author's labels", () => {
  const mark = (series, count = 4, root = {}) => (look.marks(root, series, count), series);
  assert.equal(mark([{type: "bar"}])[0].label.show, true);
  assert.equal(mark([{type: "bar"}], 13)[0].label, undefined);
  assert.equal(mark([{type: "bar"}, {type: "bar"}])[0].label, undefined);
  assert.equal(mark([{type: "bar", coordinateSystem: "polar"}])[0].label, undefined);
  assert.deepEqual(mark([{type: "bar", label: {show: false}}])[0].label, {show: false});
});

test("graph nodes without places are laid out; placed ones are left alone", () => {
  const free = [{type: "graph", data: [{name: "a"}]}], placed = [{type: "graph", data: [{name: "a", x: 1, y: 2}]}];
  look.marks({}, free, 1);
  look.marks({}, placed, 1);
  assert.equal(free[0].layout, "circular");
  assert.equal(placed[0].layout, undefined);
});

test("a colour scale with no place lies under the plot, a placed one stays", () => {
  const free = {xAxis: {}, yAxis: {}, visualMap: {min: 0, max: 5}};
  const placed = {xAxis: {}, yAxis: {}, visualMap: {min: 0, max: 5, right: 0}};
  const room = {size: 15};
  assert.ok(look.grid(free, room).bottom > look.grid(placed, room).bottom);
  assert.equal(free.visualMap.orient, "horizontal");
  assert.deepEqual(placed.visualMap, {min: 0, max: 5, right: 0});
});

test("an exported picture has one typeface and leaves the chart as it was", () => {
  const draw = () => 1, option = {textStyle: {fontFamily: '"A", b'}, series: [{label: {fontFamily: "c", formatter: draw}, data: [1]}]};
  const copy = look.setFace(option, "'M'");
  assert.equal(copy.textStyle.fontFamily, "'M'");
  assert.equal(copy.series[0].label.fontFamily, "'M'");
  assert.equal(copy.series[0].label.formatter, draw);
  assert.equal(option.textStyle.fontFamily, '"A", b');
});
