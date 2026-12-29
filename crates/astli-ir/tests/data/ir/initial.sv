// What a variable starts as is all that the bits of it ever hold that nothing
// writes, and is what drives them. In those that something writes, even an
// `initial`, only simulation has it, and so it is where it is no constant.
package pkg;
  function automatic logic [7:0] triple(logic [7:0] v);
    return v + 2 * v;
  endfunction
endpackage

interface bus_if;
  logic [3:0] fixed = 4'h7;
  logic [3:0] driven = 4'h1;
  modport user (input fixed, output driven);
endinterface

module top (
  input logic clk,
  input logic [1:0] at,
  input logic [7:0] x,
  output logic [7:0] looked_up, computed, kept_o, local_o, counted_o, partial_o,
  output logic [7:0] rows_o,
  output logic [3:0] low = 4'hc,
  output logic [3:0] through,
  output logic [3:0] unwritten = 4'h9
);
  logic [7:0] rom[4] = '{8'h11, 8'h22, 8'h33, 8'h44};
  logic [7:0] tripled = pkg::triple(8'd5);
  struct {
    logic [3:0] id;
    logic [3:0] data[2];
  } fields = '{id: 4'h3, data: '{4'h5, 4'h6}};
  assign looked_up = rom[at];
  assign computed = tripled ^ {fields.id, fields.data[1]};

  // A block's own variable, too.
  always_comb begin
    static logic [7:0] offset = 8'd3;
    local_o = x + offset;
  end

  logic [7:0] counted = 8'd3;
  always_ff @(posedge clk) counted <= x;
  assign counted_o = counted;
  // Bits that nothing writes keep it, whatever writes the rest.
  logic [7:0] partial = 8'h55;
  always_ff @(posedge clk) partial[5:2] <= x[3:0];
  assign partial_o = partial;
  assign low[0] = x[0];
  // An index may write any row, a constant one only its own.
  logic [7:0] some_rows[4] = '{8'h1, 8'h2, 8'h3, 8'h4}, any_row[4] = '{default: 8'h5};
  always_ff @(posedge clk) begin
    some_rows[1] <= x;
    any_row[at] <= x;
  end
  assign rows_o = some_rows[at] ^ any_row[at];
  logic [7:0] loaded = 8'd4, copied = x;
  initial loaded = 8'd5;
  assign kept_o = '0;

  bus_if bus ();
  user u_user (.bus);
  assign through = bus.driven;
endmodule

module user (bus_if.user bus);
  assign bus.driven = ~bus.fixed;
endmodule
