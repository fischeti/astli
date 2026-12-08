// A process is judged in each body the tops build: `u_gated` builds
// `chooser` with `Full` off, where `y_o` is kept when `en_i` is low, though
// at its defaults every path assigns it.
module chooser #(
  parameter bit Full = 1'b1
) (
  input  logic en_i,
  input  logic a_i,
  output logic y_o
);
  always_comb begin
    if (Full) y_o = a_i;
    else if (en_i) y_o = a_i;
  end
endmodule

module instances_top (
  input  logic en_i,
  input  logic a_i,
  output logic full_o,
  output logic gated_o
);
  chooser u_full (
    .en_i,
    .a_i,
    .y_o(full_o)
  );
  chooser #(.Full(1'b0)) u_gated (
    .en_i,
    .a_i,
    .y_o(gated_o)
  );
endmodule
