// A dynamic array or a queue takes an array of either kind or of a fixed
// size, whose elements are of an equivalent type, and an array of a fixed
// size takes either of them; a concatenation and a pattern take the type of
// what they are given to.
module sink import p::*; #(parameter word_q_t Words = '{}) (input int in_i [$], output byte bytes_o [2]);
endmodule

package p;
  typedef int word_q_t [$];
endpackage

module top;
  typedef struct {int id;} entry_t;
  typedef struct packed {logic [3:0] hi, lo;} pair_t;
  typedef logic [7:0] octet_t;
  typedef enum logic [7:0] {Idle, Busy} state_e;
  typedef int four_t [4];
  class base; endclass
  class derived extends base; endclass

  int words [$];
  int bounded [$:7];
  int dynamic [];
  int fixed [4];
  int count;
  bit signed [31:0] vectors [$];
  int unsigned naturals [$];
  integer integers [$];
  bit flag;
  logic [7:0] octets [$];
  logic [0:7] reversed [$];
  octet_t named [$];
  pair_t pairs [$];
  state_e states [$];
  byte bytes [$];
  string names [$];
  string text;
  entry_t entries [$];
  int by_name [string];
  int queues [$][$];
  int jagged [][];
  int rows [$][4];
  int long_rows [$][5];
  int matrix [2][4];
  octet_t octet_rows [2][4];
  base bases [$];
  derived deriveds [$];

  import "DPI-C" function void foreign(input int values [][]);

  function automatic int total(int values []);
    return values.sum();
  endfunction

  function automatic p::word_q_t copy(bit wrong);
    if (wrong) return octets;
    return dynamic;
  endfunction

  localparam octet_t Octets [2] = '{1, 2};
  int started [$] = octets;
  logic [7:0] in_i [$];
  byte signed_o [$];
  logic [7:0] unsigned_o [];
  sink u_right (.in_i(words), .bytes_o(signed_o));
  sink u_named (.in_i, .bytes_o(unsigned_o));
  sink #(.Words(Octets)) u_wrong (.in_i(octets), .bytes_o());

  initial begin
    // Each of these is right.
    words = dynamic;
    dynamic = words;
    words = bounded;
    words = fixed;
    fixed = words;
    fixed = dynamic;
    words = fixed[1:2];
    fixed[1:2] = words;
    words = vectors;
    octets = reversed;
    octets = named;
    octets = pairs;
    words = {};
    words = '{};
    words = {words, 1, count, octets};
    words = '{1, 2};
    words = flag ? {count, 1} : {count};
    fixed = flag ? {fixed} : {count, count, count, count};
    words = {>>{octets}};
    words = words.find with (item > 3);
    words = octets.find_index with (item > 3);
    words = p::word_q_t'(octets);
    names = by_name.find_index with (item > 0);
    bytes = "text";
    bytes = text;
    count = total(fixed) + total(words);
    bases = {deriveds};
    // An array inside one may be of another kind.
    queues = jagged;
    queues = rows;
    matrix = jagged;
    matrix = rows;
    foreign(matrix);
    queues[0] = dynamic;
    // None of these is.
    words = octets;
    words = octets.find with (item > 3);
    words = entries.find with (item.id > 0);
    words <= octets;
    words = naturals;
    words = integers;
    dynamic = octets;
    words = octet_rows[0];
    fixed = octets;
    octets = states;
    states = octets;
    names = bytes;
    words = by_name.find_index with (item > 0);
    words = flag ? octets : octets;
    words = count;
    words = text;
    words = "text";
    count = total(octets);
    queues = words;
    queues[0] = octets;
    rows = long_rows;
    matrix = octet_rows;
    bases = deriveds;
  end
endmodule
