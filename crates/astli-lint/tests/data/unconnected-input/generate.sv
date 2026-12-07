// An instance in a generate block is as written, whether or not it is
// built.
module s (input logic a, input logic b, output logic o);
  assign o = a & b;
endmodule

module t #(parameter bit Fast = 0);
  logic x, o;
  if (Fast) begin : gen_fast
    s u_s (.a(x), .o(o));
  end
endmodule
