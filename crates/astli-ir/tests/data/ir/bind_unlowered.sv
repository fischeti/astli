// What a `bind` adds is lowered as far as it goes, and what astli does not
// lower of a connection is told where it is written, in the file of the
// `bind`.
module monitor (input logic [1:0] data, output logic [1:0] seen);
  assign seen = data;
endmodule

module stage (input logic [3:0] d, output logic [3:0] q);
  logic [3:0] pair;
  logic [1:0] sel;
  assign sel = d[1:0];
  assign q = pair;
endmodule

module top (input logic [3:0] d, output logic [3:0] q);
  stage u_a (.d, .q);
endmodule

bind stage monitor u_picked (.data(d[1:0]), .seen(pair[sel+:2]));
