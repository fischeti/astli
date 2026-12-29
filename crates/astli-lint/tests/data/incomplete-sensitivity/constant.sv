// A signal that nothing changes needs no waiting for: a table an `initial`
// fills, or one given constants. A branch a parameter turns off reads
// nothing.
module table_read #(
  parameter bit Bypass = 1'b0
) (
  input  logic [1:0] at_i,
  input  logic       a_i,
  output logic [3:0] y_o
);
  logic filled [4];
  initial $readmemh("table.hex", filled);
  always @(at_i) y_o[0] = filled[at_i];

  wire [3:0] fixed = 4'b0110;
  always @(at_i) y_o[1] = fixed[at_i];

  localparam logic [3:0] Table = 4'b1001;
  always @(at_i) y_o[2] = Table[at_i];

  always @(at_i) begin
    if (Bypass) y_o[3] = a_i;
    else y_o[3] = at_i[0];
  end
endmodule

// One instance leaves the branch on, so its list is short.
module table_top (
  input  logic [1:0] at_i,
  input  logic       a_i,
  output logic [7:0] y_o
);
  table_read u_off (.at_i, .a_i, .y_o(y_o[3:0]));
  chosen #(.Bypass(1'b0)) u_without (.at_i, .a_i, .y_o(y_o[4]));
  chosen #(.Bypass(1'b1)) u_with (.at_i, .a_i, .y_o(y_o[5]));
  assign y_o[7:6] = '0;
endmodule

module chosen #(
  parameter bit Bypass = 1'b0
) (
  input  logic [1:0] at_i,
  input  logic       a_i,
  output logic       y_o
);
  always @(at_i) begin
    if (Bypass) y_o = a_i;
    else y_o = at_i[0];
  end
endmodule
