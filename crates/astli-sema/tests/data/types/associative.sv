// An associative array is a type of its key and its element, whatever the
// key: an integral type, a string, an enum, a class, a struct, a type
// parameter, or `[*]`, any integral value. It nests with the other
// dimensions, the first the outermost. A select by a key is the element, as
// wide a key as it is given; a method returns what the standard says, with
// the key's type where it gives keys. A queue's bound changes no type.
package p;
  typedef enum logic [1:0] {Idle, Busy} state_e;
  typedef struct packed {
    logic [3:0] id;
    logic last;
  } tag_t;
endpackage

class item;
endclass

class boxed #(int W = 8);
endclass

module m #(
  parameter type key_t = logic [47:0],
  parameter int Depth = 4
);
  logic [7:0] by_int [int];
  logic [7:0] by_vector [bit [15:0]];
  logic [7:0] by_byte [byte unsigned];
  logic [7:0] by_string [string];
  logic [7:0] by_enum [p::state_e];
  logic [7:0] by_struct [p::tag_t];
  logic [7:0] by_class [item];
  logic [7:0] by_special [boxed #(4)];
  logic [7:0] by_param [key_t];
  logic [7:0] by_any [*];
  // A constant is a size, not a key.
  logic [7:0] sized [Depth];

  int rows [string][4];
  int columns [4][string];
  int lists [string][$];
  int nested [string][int];
  item items [string];
  int bounded [$:Depth-1];

  logic [7:0] a, b;
  int c, d, e, n, x, y;
  string s;
  string keys [$];
  logic f;

  assign a = by_string["a"];
  assign b = by_any[8'd3];
  assign f = by_int[1][0];
  assign c = rows["a"][2];
  assign d = columns[2]["a"];
  assign e = nested["a"][1];
  assign n = by_string.num();
  assign n = by_string.num;
  assign n = by_string.size();
  assign n = by_string.exists("a");
  assign n = by_string.first(s);
  assign n = by_string.last(s);
  assign n = by_string.next(s);
  assign n = by_string.prev(s);
  assign n = lists["a"].size();
  assign x = nested["a"].num();
  assign keys = by_string.find_first_index();
  assign y = bounded.pop_front();
endmodule
