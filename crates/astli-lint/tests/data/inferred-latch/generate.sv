// A process in a generate block is judged in each block the defaults
// build, with its genvar's value, and not in one they do not build.
module generate_paths #(
  parameter int unsigned Lanes = 2
) (
  input  logic                   en_i,
  input  logic [Lanes-1:0]       d_i,
  output logic [Lanes-1:0]       a_o,
  output logic [Lanes-1:0]       b_o,
  output logic [2*Lanes-1:0]     c_o
);
  for (genvar g = 0; g < Lanes; g++) begin : gen_lane
    always_comb begin
      a_o[g] = d_i[g];
    end
    always_comb begin
      if (en_i) b_o[g] = d_i[g];
    end
  end

  if (Lanes == 1) begin : gen_one
    always_comb begin
      c_o[1:0] = {2{d_i}};
    end
  end else begin : gen_more
    always_comb begin
      c_o = {d_i, d_i};
    end
  end
endmodule
