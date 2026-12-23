// What the array methods return, called with or without parentheses and
// with a `with` clause or without: a locator a queue of elements or of
// indices, a reduction one element or one of what `with` gives, `map` an
// array of the same shape. The iterator is an element, and its index method
// gives an index of the dimension it is asked for.
module m;
  typedef struct packed {
    logic [3:0] id;
    logic last;
  } beat_t;
  typedef struct {int index; string name;} entry_t;

  logic [7:0] fixed [4];
  logic [7:0] dynamic [];
  logic [7:0] list [$:7];
  logic [7:0] by_name [string];
  logic [7:0] by_any [*];
  logic [7:0] grid [2][string];
  beat_t beats [$];
  entry_t entries [$];
  string words [3];

  logic bits [1024];

  // Locators: elements.
  assign list = fixed.find with (item > 5);
  assign list = dynamic.find(x) with (x == x.index);
  assign list = list.find_first() with (item === 8'hxx);
  assign list = by_name.find_last with (item.index == "a");
  assign list = by_any.find with (item == 1);
  assign beats = beats.find with (item.last && item.id == 3);
  assign list = fixed.min;
  assign list = fixed.max();
  assign words = words.max with (item.atoi);
  assign list = dynamic.unique(x) with (x < 5);
  // Indices.
  assign list = fixed.find_index with (item == 3);
  assign list = by_name.find_first_index with (item == 3);
  assign list = list.find_last_index(s) with (s > 2);
  assign list = fixed.unique_index;
  // A method of what one returns.
  assign list = fixed.find(x) with (x > 5).unique;
  assign list[0] = fixed.unique.size;
  assign list[0] = fixed.find_first with (item == 1).size();
  // Reductions.
  assign list[0] = fixed.sum;
  assign list[0] = fixed.sum with (int'(item));
  assign list[0] = beats.xor() with (item.id);
  assign list[0] = bits.sum with (int'(item));
  assign list[0] = grid.sum with (item.sum with (item + 16'd1));
  // `map`.
  assign fixed = fixed.map with (item + 9'd1);
  assign dynamic = dynamic.map(a) with (a == fixed[a.index]);
  assign by_name = by_name.map() with (real'(item));
  // An index of a later dimension, one a call names, and a member that
  // hides the index method.
  assign list = grid.find with (item.index(1) == item.index(2));
  assign list = entries.find(e, at) with (e.index != e.at);
  assign list = entries.map with (item.index);
endmodule
