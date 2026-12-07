// A declaration hiding a name a wildcard import brings in is legal, and
// hides it as silently: the package's is what the name meant without it. An
// explicit import is no wildcard, and a name the package lacks is no hiding.
package pkg;
  localparam int Depth = 8;
  localparam int Width = 4;
  logic [3:0] shared;
endpackage

module imports import pkg::*; #(
  parameter int Depth = 16
) (
  input  logic [3:0] a,
  output logic [3:0] y
);
  logic [3:0] shared;
  logic [3:0] mine;

  always_comb begin
    logic [3:0] shared;
    int Width;
    shared = a;
  end

  assign y = shared ^ mine;
endmodule

module block_import;
  always_comb begin
    import pkg::*;
    int Width;
  end
endmodule
